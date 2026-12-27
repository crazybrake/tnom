//! The restored client: it comes back into each chat of the opened copy
//! of the keys by itself. It writes a request with a return link into
//! the log of the chat (`return_record.rs`), waits for the answer of a
//! member, and joins with it as a new own device does.

use super::adopt::commit_rekey;
use super::devices::unauthorized;
use super::gateway::GatewayId;
use super::key_copy::KeyCopy;
use super::restore::RestoredChat;
use super::return_record::{
    answer_leaf, open_answer, request_record, Answer,
};
use super::state::*;
use super::sync::may_send;
use super::transfer::{
    came_back, chat_of, drop_sealed, join_direct, join_group_chat,
    known_caps, reads_only, ChatOffer,
};
use super::{tree_object, Client, ClientProblem, ConnectionInfo, Problem};
use crate::backup::FileError;
use crate::chat_crypto::{
    self, OtherKeys, PendingEpoch, ReplacedByReturn,
};
use crate::group::device::{
    next_number, sign_numbered, LinkKind, Numbered,
};
use crate::group::{
    extension, forget_signer, load_signer, new_identity, GroupKind,
    GroupState, LogRef, MemberId,
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{
    Blob, Fixed, Operation, Record, Reply, Token, WatchLog, MAX_FETCH,
};
use openmls::prelude::KeyPackageRef;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const DAY: u64 = 24 * 60 * 60;
/// A request with no answer goes again after this time: its record on
/// the server lives for 14 days.
const ASK_AGAIN: u64 = 7 * DAY;
/// The most requests of one chat in 24 hours, so that a bad member
/// cannot start an endless exchange.
const MAX_ASKS: usize = 3;
/// A member can act on a request while its record is on the server.
const ASK_LIFE: u64 = 14 * DAY;
/// So many records of a chat that do not open before the proof show that
/// it is not the real one.
const MAX_UNOPENED: u8 = 3;
/// More steps than the work after a join has.
const MAX_STEPS: usize = 6;

/// Where the return into one chat stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnState {
    /// A member that is online brings the person back.
    Waiting,
    /// The tokens of the copy are old, or the person only read the
    /// group: the server takes no request.
    NeedsInvitation,
    /// The server does not know the log of the chat any more.
    Gone,
}

/// A chat of the copy into which this client comes back. Its root key
/// is in the vault as the one of a live chat. It has no `Debug`: it
/// holds tokens.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Returning {
    pub gid: Blob,
    pub kind: GroupKind,
    pub root: MemberId,
    pub gateway: GatewayId,
    pub log: LogRef,
    pub manage: Option<Token>,
    pub peer: Option<MemberId>,
    pub creator: Option<MemberId>,
    /// The highest link number of the person, with the requests of this
    /// client.
    pub number: u64,
    pub asks: Vec<Ask>,
    pub state: ReturnState,
    /// The last record of the log that this client read for an answer.
    #[serde(default)]
    pub cursor: u64,
    /// The chat is live. The entry stays while a member can still act on
    /// another request of this client.
    #[serde(default)]
    pub joined: bool,
    /// The own name of the archive, until the new leaf has it.
    #[serde(default)]
    pub own_name: Option<String>,
    /// No other member can change the tokens that the lost devices know.
    #[serde(default)]
    pub rotate: bool,
    /// The MLS records after the join that did not open. None after the
    /// proof, or, with no `maker`, after one that opened.
    #[serde(default)]
    pub unopened: Option<u8>,
    /// The epoch of the join: no earlier record can open.
    #[serde(default)]
    pub epoch: u64,
    /// The record with the answer that joined.
    #[serde(default)]
    pub answer: u64,
    /// The person that made the welcome of a group, until a record of
    /// another one proves that the group is the real one.
    #[serde(default)]
    pub maker: Option<MemberId>,
    /// The other members that the archive knows, for the same proof.
    #[serde(default)]
    pub known: Vec<MemberId>,
    /// Other tokens of the chat, of a false group or of before it. They
    /// follow when the log refuses the ones of `log` or, after a join,
    /// the manage token of the chat.
    #[serde(default)]
    pub spare: Option<Tokens>,
}

/// The tokens of a chat that can change. It has no `Debug`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tokens {
    pub write: Token,
    pub manage: Option<Token>,
    /// The ones of `log` came later.
    #[serde(default)]
    pub older: bool,
}

impl Tokens {
    /// The ones of a live chat; none for a reader.
    fn of(chat: &Chat) -> Option<Self> {
        let write = chat.log.as_ref()?.write.clone();
        (write != Fixed([0; 32])).then(|| Self {
            write,
            manage: chat.manage.clone(),
            older: false,
        })
    }

    fn go_into(self, one: &mut Returning) {
        one.log.write = self.write;
        if self.manage.is_some() {
            one.manage = self.manage;
        }
    }
}

/// One request of this client in the log of a chat.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ask {
    pub leaf: MemberId,
    pub at: u64,
    /// None until the server or its log named the number.
    pub seq: Option<u64>,
    /// The record, while `seq` is not known.
    #[serde(default)]
    pub request: Option<Blob>,
    /// A member gave a bad answer to it.
    #[serde(default)]
    pub over: bool,
    /// The reference of its key package, whose keys stay for a second
    /// answer.
    #[serde(default)]
    pub package: Option<KeyPackageRef>,
}

/// The return that waits for a chat with this group ID.
pub(super) fn waiting<'a>(
    state: &'a State,
    gid: &[u8],
) -> Option<&'a Returning> {
    let waits = |one: &&Returning| !one.joined && one.gid.data() == gid;
    state.returning.iter().find(waits)
}

/// The logs in which this client waits for an answer.
pub(super) fn logs(
    state: &State,
) -> impl Iterator<Item = (GatewayId, WatchLog)> + '_ {
    state.returning.iter().filter(|one| one.reads()).map(|one| {
        let (log, read) = (one.log.log.clone(), one.log.read.clone());
        (one.gateway, WatchLog { log, read, after: one.cursor })
    })
}

/// The return into this chat ends: the person removed the restored
/// chat or joined it in another way, or another device came back. The
/// root key goes with the last chat that has it.
pub(super) fn give_up(
    conn: &Connection,
    state: &mut State,
    gid: &[u8],
) -> Result<()> {
    let gone = |one: &mut Returning| one.gid.data() == gid;
    let ended: Vec<_> = state.returning.extract_if(.., gone).collect();
    for one in ended {
        for ask in &one.asks {
            forget_ask(conn, state, ask)?;
        }
        super::kept::forget_root(conn, state, &one.root)?;
    }
    Ok(())
}

/// Erases the keys of a request. The leaf of a chat stays.
fn forget_ask(conn: &Connection, state: &State, ask: &Ask) -> Result<()> {
    if let Some(package) = &ask.package {
        chat_crypto::forget_package(conn, package)?;
    }
    let mut chats = state.chats.iter();
    if !chats.any(|chat| chat.leaf.as_ref() == Some(&ask.leaf)) {
        forget_signer(conn, &ask.leaf)?;
    }
    Ok(())
}

/// Looks at a record of a chat after a return: `opened` has the person
/// that sent it, if MLS names one, or the error of its opening. True
/// when the chat waits for an answer, now or since before. Then another
/// request of this client took the leaf, or nothing opens, so that the
/// welcome was of another group than the one of the log.
pub(super) fn judge(
    conn: &Connection,
    state: &mut State,
    index: usize,
    record: &Record,
    opened: Result<Option<&MemberId>, &anyhow::Error>,
) -> Result<bool> {
    let chat = &state.chats[index];
    let of_chat = |one: &&mut Returning| {
        chat.group.as_deref() == Some(one.gid.data())
    };
    let Some(one) = state.returning.iter_mut().find(of_chat) else {
        return Ok(false);
    };
    if !one.joined {
        return Ok(chat.lost);
    }
    // the maker removed the person: the records after it are not for
    // this client
    if matches!(chat.stage, Stage::Closed) {
        return Ok(false);
    }
    let error = match opened {
        Ok(sender) => {
            if sender.is_some_and(|sender| one.proves(sender)) {
                one.maker = None;
            }
            // the maker of a false group can write in it, so its own
            // records do not end the count
            if one.maker.is_none() {
                one.unopened = None;
            }
            return Ok(false);
        }
        Err(error) if error.is::<rusqlite::Error>() => return Ok(false),
        Err(error) => error,
    };
    if let Some(ReplacedByReturn(leaf)) = error.downcast_ref() {
        one.unopened = None;
        if !one.asks.iter().any(|ask| ask.leaf == *leaf) {
            return Ok(false);
        }
        // the answer to the other request can be with older tokens. a
        // false group can hold this commit too, so the ones before stay
        let tokens = Tokens::of(chat);
        if let Some(tokens) =
            tokens.filter(|tokens| tokens.write != one.log.write)
        {
            let write = one.log.write.clone();
            let manage = one.manage.clone();
            one.spare = Some(Tokens { write, manage, older: true });
            tokens.go_into(one);
        }
    } else if error.is::<chat_crypto::SelfRemoved>() {
        one.unopened = None;
        return Ok(false);
    } else {
        let Some(count) = &mut one.unopened else { return Ok(false) };
        // a repeated or a very old record is of the group, or can be
        if !error.is::<OtherKeys>() && !error.is::<PendingEpoch>() {
            return Ok(false);
        }
        let bytes = record.payload.as_ref().map_or(&[][..], Blob::data);
        let gid = one.gid.data();
        if !chat_crypto::can_open(conn, gid, one.epoch, bytes)? {
            return Ok(false);
        }
        *count += 1;
        if *count < MAX_UNOPENED {
            return Ok(false);
        }
        for ask in &mut one.asks {
            ask.over = true;
        }
        // a bad member gave these, but they can be the new ones
        let tokens = Tokens::of(chat)
            .filter(|tokens| tokens.write != one.log.write);
        one.spare = tokens.or(one.spare.take());
    }
    one.joined = false;
    one.state = ReturnState::Waiting;
    // a real answer can be anywhere after the one that joined
    one.cursor = one.answer;
    chat_crypto::clear_pending(conn, one.gid.data())?;
    let chat = &mut state.chats[index];
    chat.pending_commit = None;
    chat.rotation = None;
    chat.lost = true;
    drop_sealed(state, index);
    Ok(true)
}

/// Whether an answer can still bring this lost chat back.
pub(super) fn can_come_back(state: &State, gid: &[u8]) -> bool {
    waiting(state, gid).is_some_and(|one| {
        one.state == ReturnState::Waiting || one.reads()
    })
}

/// Whether the chat came back by a welcome whose maker can have made a
/// false group, and no other member proved it. A chat that waits again,
/// as its group was false, has no proof either.
pub(super) fn unproved(state: &State, index: usize) -> bool {
    let chat = &state.chats[index];
    let gid = chat.group.as_deref();
    let waits = || gid.is_some_and(|gid| waiting(state, gid).is_some());
    maker(state, chat).is_some() || (chat.lost && waits())
}

/// The maker of the welcome of a live chat with no proof, or of a chat
/// that ended before the proof. It is what the person sees of
/// `unproved`: a chat that waits again has its own state.
pub(super) fn maker<'a>(
    state: &'a State,
    chat: &Chat,
) -> Option<&'a MemberId> {
    let gid = chat.group.as_deref();
    let of_chat =
        |one: &&Returning| one.joined && gid == Some(one.gid.data());
    let live = state.returning.iter().find(of_chat);
    let ended = || super::kept::ended(state, gid)?.maker.as_ref();
    live.and_then(|one| one.maker.as_ref()).or_else(ended)
}

/// Whether a departing chat waits with its leave: the leave would go
/// into a group with no proof, or a member can still answer a request
/// with a new leaf, which then leaves. It ends with the last request.
pub(super) fn holds_leave(state: &State, index: usize, now: u64) -> bool {
    let chat = &state.chats[index];
    let gid = chat.group.as_deref();
    let mut all = state.returning.iter();
    let one = all.find(|one| gid == Some(one.gid.data()));
    unproved(state, index)
        && !matches!(chat.stage, Stage::Closed)
        && one.is_some_and(|one| {
            one.state != ReturnState::Gone
                && one.asks.iter().any(|ask| !is_over(ask, now))
        })
}

/// Holds a start of new tokens in a chat with no proof. True when it
/// waits. A start that goes on does the one of the return too.
pub(super) fn holds_start(state: &mut State, index: usize) -> bool {
    let held = unproved(state, index);
    let gid = state.chats[index].group.as_deref();
    let mut all = state.returning.iter_mut();
    let of_chat =
        |one: &&mut Returning| one.joined && gid == Some(one.gid.data());
    if let Some(one) = all.find(of_chat) {
        one.rotate = held;
    }
    held
}

/// Another manage token for a chat whose server refused `refused`. It is
/// given one time.
pub(super) fn spare_manage(
    state: &mut State,
    index: usize,
    refused: &Token,
) -> Option<Token> {
    let gid = state.chats[index].group.as_deref();
    let mut all = state.returning.iter_mut();
    let one = all.find(|one| one.joined && gid == Some(one.gid.data()))?;
    let manage = one.spare.as_mut()?.manage.take();
    manage.filter(|manage| manage != refused)
}

/// The manage token of a live chat for a copy of the keys. The maker of
/// a false group can hide that the person is a manager, so in a group
/// with no proof the token of the opened copy stays.
pub(super) fn known_manage(state: &State, chat: &Chat) -> Option<Token> {
    let gid = chat.group.as_deref();
    let mut all = state.returning.iter();
    let kept =
        all.find(|one| one.maker.is_some() && gid == Some(one.gid.data()));
    let kept = kept.and_then(|one| one.manage.as_ref());
    chat.manage.as_ref().or(kept).cloned()
}

/// The persons that the opened archive knows, while a group has no
/// proof: the maker of a false group can hide them.
pub(super) fn hidden<'a>(state: &'a State, gid: &Blob) -> &'a [MemberId] {
    let mut all = state.returning.iter();
    let one = all.find(|one| one.maker.is_some() && one.gid == *gid);
    let ended = || super::kept::ended(state, Some(gid.data()));
    one.map(|one| &one.known)
        .or_else(|| ended().map(|one| &one.known))
        .map_or(&[], Vec::as_slice)
}

/// The highest number of a request of this client in a chat; 0 when it
/// made none.
pub(super) fn asked(state: &State, gid: &[u8]) -> u64 {
    let mut all = state.returning.iter();
    all.find(|one| one.gid.data() == gid).map_or(0, |one| one.number)
}

/// The state of a new profile from an opened copy: its servers, the root
/// keys in the vault, and one return for each chat.
pub(super) fn state_of(conn: &Connection, copy: KeyCopy) -> Result<State> {
    let mut state = State {
        gateways: Vec::new(),
        chats: Vec::new(),
        outbox: Vec::new(),
        last_chat: None,
        own: None,
        code_warning: true,
        returning: Vec::new(),
        replaced_at: None,
        kept: Vec::new(),
    };
    let mut ids = Vec::new();
    for server in copy.servers {
        let id = state.add_gateway(ConnectionInfo {
            endpoint: server.endpoint,
            pin: server.pin,
        })?;
        let gateway = state.gateway_mut(id)?;
        gateway.name = server.name;
        // with no registration it is a server of chats only, not one
        // that waits for a device link
        gateway.from_code = server.registration.is_none();
        gateway.registration = server.registration;
        ids.push(id);
    }
    state.first_gateway().map_err(|_| FileError::Damaged)?;
    if let Some(id) = state.self_gateway() {
        state.gateway_mut(id)?.self_wanted = true;
    }
    for chat in copy.chats {
        let root = chat.public_root();
        let signer = chat_crypto::root_signer(chat.root.bytes(), &root)?;
        chat_crypto::keep_signer(conn, &signer)?;
        let gateway = ids.get(usize::from(chat.server));
        state.returning.push(Returning {
            gid: chat.gid,
            kind: chat.kind,
            root,
            gateway: *gateway.ok_or(FileError::Damaged)?,
            log: chat.log,
            manage: chat.manage,
            peer: chat.peer,
            creator: chat.creator,
            number: chat.number,
            asks: Vec::new(),
            state: ReturnState::Waiting,
            cursor: 0,
            joined: false,
            own_name: None,
            rotate: false,
            unopened: None,
            epoch: 0,
            answer: 0,
            maker: None,
            known: Vec::new(),
            spare: None,
        });
    }
    Ok(state)
}

impl Returning {
    /// Whether the client reads the log for an answer.
    pub fn reads(&self) -> bool {
        !self.joined
            && self.state != ReturnState::Gone
            && !self.asks.is_empty()
    }

    /// Whether a record of `sender` shows that the group is the real
    /// one. The maker of a false group can add any new person to it, but
    /// not one that the archive knows.
    fn proves(&self, sender: &MemberId) -> bool {
        *sender != self.root
            && self.maker.as_ref() != Some(sender)
            && (self.known.is_empty() || self.known.contains(sender))
    }

    /// The newest tokens that this client knows go into `log`.
    pub fn take_newest(&mut self) {
        if self.spare.as_ref().is_some_and(|spare| !spare.older) {
            self.take_spare();
        }
    }

    /// Takes the other tokens. False when there are none.
    fn take_spare(&mut self) -> bool {
        let Some(tokens) = self.spare.take() else { return false };
        tokens.go_into(self);
        true
    }

    /// Whether a request goes out now: there is none, the last one got
    /// only a bad answer, or it is a week old. A clock that went back
    /// behind the last one counts as a week.
    fn is_due(&self, now: u64) -> bool {
        let old = |at: u64, age: u64| {
            now.checked_sub(at).is_none_or(|passed| passed >= age)
        };
        let new = |ask: &&Ask| ask.at > now || !old(ask.at, DAY);
        self.state == ReturnState::Waiting
            && self.asks.iter().filter(new).count() < MAX_ASKS
            && self
                .asks
                .last()
                .is_none_or(|ask| ask.over || old(ask.at, ASK_AGAIN))
    }

    /// The offer of the primary, made from the copy and the archive.
    fn offer(&self, from: Option<&RestoredChat>) -> ChatOffer {
        let mut offer = ChatOffer {
            gid: self.gid.clone(),
            kind: self.kind,
            log: self.log.clone(),
            manage: self.manage.clone(),
            root: self.root.clone(),
            peer: self.peer.clone(),
            creator: self.creator.clone(),
            label: None,
            own_name: None,
            own_name_revision: None,
            gateway: None,
            aliases: Vec::new(),
            verified: None,
            checked: Vec::new(),
            read_seq: 0,
        };
        let Some(RestoredChat { at, chat, .. }) = from else {
            return offer;
        };
        // the archive has the shown name, which can be no label
        let shown = match &chat.peer {
            Some(peer) => super::names::unnamed(peer),
            None => chat.title.clone(),
        };
        offer.label =
            Some(chat.label.clone()).filter(|label| *label != shown);
        offer.aliases.clone_from(&chat.aliases);
        offer.checked.clone_from(&chat.checked);
        let same = chat.own == self.root && chat.peer == self.peer;
        offer.verified =
            self.peer.clone().filter(|_| chat.verified && same).map(
                |peer| Compared { own: self.root.clone(), peer, at: *at },
            );
        offer
    }
}

fn find<'a>(state: &'a State, gid: &Blob) -> Result<&'a Returning> {
    let mut all = state.returning.iter();
    all.find(|one| one.gid == *gid).ok_or_else(invalid)
}

fn find_mut<'a>(
    state: &'a mut State,
    gid: &Blob,
) -> Result<&'a mut Returning> {
    let mut all = state.returning.iter_mut();
    all.find(|one| one.gid == *gid).ok_or_else(invalid)
}

/// Whether no member can act on a request any more. A clock that went
/// back keeps it.
fn is_over(ask: &Ask, now: u64) -> bool {
    now.checked_sub(ask.at).is_some_and(|age| age >= ASK_LIFE)
}

/// Makes a request with a new leaf and saves it before it is sent. The
/// requests that are over go.
fn make_ask(
    conn: &Connection,
    state: &mut State,
    gid: &Blob,
    now: u64,
) -> Result<()> {
    let one = find_mut(state, gid)?;
    let over = one.asks.extract_if(.., |ask| is_over(ask, now));
    for ask in over.collect::<Vec<_>>() {
        forget_ask(conn, state, &ask)?;
    }
    let one = find_mut(state, gid)?;
    let root = load_signer(conn, &one.root)?;
    let (signer, credential, leaf) = new_identity(conn)?;
    let number = next_number(one.number, now)?;
    let numbered = Numbered { number, kind: LinkKind::Return };
    let link = sign_numbered(&root, one.gid.data(), &leaf, numbered)?;
    let extensions = extension::member_extensions(None, Some(&link))?;
    let package =
        chat_crypto::key_package(conn, &signer, credential, extensions)?;
    one.number = number;
    one.asks.push(Ask {
        leaf,
        at: now,
        seq: None,
        request: Some(request_record(&package)?),
        over: false,
        package: Some(chat_crypto::package_ref(conn, &package)?),
    });
    Ok(())
}

/// Joins the chat with an opened answer in the record `seq`. An error
/// means that the answer is no good, if it is not of this device.
fn join(
    conn: &Connection,
    gid: &Blob,
    leaf: &MemberId,
    seq: u64,
    answer: &Answer,
) -> Result<()> {
    let mut state = State::load(conn)?;
    let one = find(&state, gid)?.clone();
    let archived = super::restore::archived(conn, gid)?;
    let back = chat_of(&state, gid.data());
    if back.is_some() {
        chat_crypto::forget(conn, gid.data())?;
    } else if state.chats.len() >= MAX_CHATS {
        return Err(ClientProblem(Problem::ProfileFull).into());
    }
    let mut offer = one.offer(archived.as_ref());
    offer.log.write = answer.access.write.clone();
    // the last owner has the manage token of the copy only
    if answer.access.manage.is_some() {
        offer.manage.clone_from(&answer.access.manage);
    }
    let arrival = Arrival {
        offer,
        leaf: leaf.clone(),
        step: Step::Linked,
        maker: None,
    };
    let (gateway, welcome) = (one.gateway, answer.welcome.data());
    let mut asks = one.asks.iter();
    let package = asks
        .find(|ask| ask.leaf == *leaf)
        .and_then(|ask| ask.package.as_ref());
    let keys = match package {
        Some(package) => chat_crypto::package_keys(conn, package)?,
        None => None,
    };
    let (mut chat, maker) = match one.kind {
        GroupKind::Direct => {
            let chat =
                join_direct(conn, arrival, gid.data(), welcome, gateway)?;
            (chat, None)
        }
        GroupKind::Group => {
            let (chat, maker) = join_group_chat(
                conn,
                &state,
                arrival,
                gid.data(),
                welcome,
                gateway,
            )?;
            (chat, Some(maker))
        }
    };
    // the group can be a false one, with the real answer after it
    if let (Some(package), Some(keys)) = (package, keys) {
        chat_crypto::keep_package(conn, package, &keys)?;
    }
    let of_log = |group: &GroupState| {
        group.log == one.log.log && group.read == one.log.read
    };
    ensure!(
        chat.cursor <= seq
            && chat.devices_of(&one.root) == 1
            && chat.group_state.as_ref().is_none_or(of_log),
        invalid()
    );
    known_caps(&mut chat, &answer.caps);
    let mut own_name = one.own_name.clone();
    let mut known = one.known.clone();
    if let Some(RestoredChat { chat: old, .. }) = &archived {
        known.clone_from(&old.members);
        chat.names.clone_from(&old.names);
        chat.name_members()?;
        let mut names = old.own_names.iter();
        let own = names.find(|(member, _)| *member == one.root);
        own_name = own_name.or(own.map(|(_, name)| name.clone()));
    }
    // the person read the archive, not the lines after it
    chat.read_seq = chat.cursor;
    let index = match back {
        Some(index) => {
            let old = &state.chats[index];
            let name = super::names::own_name(old, &old.own);
            own_name = own_name.or(name.map(str::to_owned));
            came_back(conn, &mut state.chats[index], chat)?;
            drop_sealed(&mut state, index);
            index
        }
        None => {
            let at = (chat.cursor, now()?);
            chat.add_events(vec![GroupEvent::CameBack], at, 0);
            state.chats.push(chat);
            state.chats.len() - 1
        }
    };
    let chat = &state.chats[index];
    let rotate = only_manager(chat);
    known.retain(|one| *one != chat.own);
    // two persons have no third one that can prove the group, unless
    // the maker hides the others
    let maker = maker.filter(|maker| {
        let group = chat.group_state.as_ref();
        group.is_none_or(|group| group.roles.len() > 2)
            || known.iter().any(|one| one != maker)
    });
    let one = find_mut(&mut state, gid)?;
    one.epoch = chat_crypto::epoch(conn, gid.data())?;
    one.answer = seq;
    one.maker = maker;
    one.known = known;
    one.joined = true;
    one.own_name = own_name;
    one.rotate = rotate;
    one.unopened = Some(0);
    for ask in &mut one.asks {
        ask.request = None;
    }
    state.save(conn)
}

/// Whether the own person holds the manage token and no other can: the
/// person that made a direct chat, or the only manager of a group.
fn only_manager(chat: &Chat) -> bool {
    let others = |group: &GroupState| {
        let mut members = group.roles.keys();
        members.any(|one| *one != chat.own && group.holds_manage(one))
    };
    chat.manage.is_some() && !chat.group_state.as_ref().is_some_and(others)
}

/// The next step after a return.
#[derive(Debug, PartialEq)]
enum Next {
    /// Nothing to do now.
    Wait,
    /// The leaf gets a number above each request of this client, so
    /// that no other one can take it.
    Rekey(u64),
    /// The lost devices must not keep the tokens.
    Rotate,
    Rename(String),
    /// The chat has an own name.
    Named,
    /// No member can act on the requests any more: only new tokens are
    /// still to come.
    Shorten,
    End,
}

/// Reads the state only. After `ASK_LIFE` no step that fails keeps the
/// return.
fn next_step(state: &State, gid: &Blob, now: u64) -> Result<Next> {
    let one = find(state, gid)?;
    let index = chat_of(state, gid.data());
    let chat = index.map(|index| &state.chats[index]);
    // `kept` has what a later return needs of a closed one
    let goes_on = |chat: &&Chat| {
        !chat.replaced && !matches!(chat.stage, Stage::Closed)
    };
    let Some(chat) = chat.filter(goes_on) else {
        return Ok(Next::End);
    };
    // a false group can start new tokens, or hide that the person is a
    // manager, so a manager waits for the proof also with nothing to do
    let manages = chat.manage.is_some() || one.manage.is_some();
    // the server can refuse the new tokens that did not go out yet, and
    // then the spare ones are needed
    let rotate = chat.rotation.is_some()
        || one.rotate && chat.manage.is_some()
        || one.maker.is_some() && manages;
    let over = one.asks.last().is_none_or(|ask| is_over(ask, now));
    if over && !rotate {
        return Ok(Next::End);
    }
    if over && !(one.asks.is_empty() && one.own_name.is_none()) {
        return Ok(Next::Shorten);
    }
    let writes = may_send(chat) && !reads_only(chat);
    let due = one.rotate && chat.manage.is_some() && one.maker.is_none();
    // the write token of the chat can be an old one: no commit goes out
    // before the new tokens
    let spare = one.spare.as_ref().is_some_and(|one| one.manage.is_some());
    if due && spare && writes && chat.rotation.is_none() {
        return Ok(Next::Rotate);
    }
    let free = chat.pending_commit.is_none() && chat.rotation.is_none();
    if free && writes {
        if !over && chat.link_number < one.number {
            return Ok(Next::Rekey(next_number(one.number, now)?));
        }
        if due {
            return Ok(Next::Rotate);
        }
        if let Some(name) = &one.own_name {
            // a direct chat has no own names, and a new one stays
            let named = chat.kind == GroupKind::Direct
                || super::names::own_name(chat, &chat.own).is_some();
            return Ok(if named {
                Next::Named
            } else {
                Next::Rename(name.clone())
            });
        }
    }
    let done = free
        && !rotate
        && one.asks.len() == 1
        && one.unopened.is_none()
        && one.own_name.is_none();
    Ok(if done { Next::End } else { Next::Wait })
}

/// What the work after a return did.
#[derive(PartialEq)]
enum Work {
    /// Nothing to do now.
    None,
    /// The saved return changed.
    Saved,
    /// A commit or a rotation of the chat waits for the server.
    Started,
}

fn settle(
    conn: &Connection,
    state: &mut State,
    gid: &Blob,
    now: u64,
) -> Result<Work> {
    let step = next_step(state, gid, now)?;
    let index = chat_of(state, gid.data());
    let (Some(index), true) = (index, step != Next::End) else {
        give_up(conn, state, gid.data())?;
        return Ok(Work::Saved);
    };
    let chat = &mut state.chats[index];
    match step {
        Next::Wait => return Ok(Work::None),
        Next::Rekey(number) => {
            let started = commit_rekey(conn, chat, Some(number))?;
            return Ok(if started { Work::Started } else { Work::None });
        }
        Next::Rotate => {
            super::direct_tokens::set_new(chat)?;
            find_mut(state, gid)?.rotate = false;
            return Ok(Work::Started);
        }
        Next::Rename(name) => {
            super::names::start_rename(conn, chat, Some(&name), false)?;
            return Ok(Work::Started);
        }
        Next::Named => find_mut(state, gid)?.own_name = None,
        Next::Shorten => {
            let one = find_mut(state, gid)?;
            one.own_name = None;
            for ask in std::mem::take(&mut one.asks) {
                forget_ask(conn, state, &ask)?;
            }
        }
        Next::End => {}
    }
    Ok(Work::Saved)
}

/// Whether an error of a join is of this device: the answer can be good.
fn is_local(error: &anyhow::Error) -> bool {
    error.is::<rusqlite::Error>() || error.is::<ClientProblem>()
}

impl Client {
    /// The number of chats that wait for a member to come online.
    pub fn returning(&self) -> Result<usize> {
        let state = self.state()?;
        let waits = |one: &&Returning| {
            !one.joined && one.state == ReturnState::Waiting
        };
        Ok(state.returning.iter().filter(waits).count())
    }

    /// Whether the person came back on another device, so that this one
    /// is an old one. The first chat that shows it is enough.
    pub fn replaced(&self) -> Result<bool> {
        Ok(self.state()?.replaced_at.is_some())
    }

    /// Goes on with the return into each chat. An error of one server or
    /// chat stops no other; the first one is the result.
    pub fn comeback_at(&mut self, now: u64) -> Result<()> {
        let mut first = None;
        let state = self.state()?;
        for one in &state.returning {
            let result = if one.joined {
                self.settle_return(&one.gid, now)
            } else {
                self.come_back_into(&one.gid, now)
            };
            if let Err(error) = result {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }

    fn change_returning(
        &mut self,
        gid: &Blob,
        change: impl FnOnce(&Connection, &mut Returning) -> Result<()>,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            change(conn, find_mut(&mut state, gid)?)?;
            state.save(conn)
        })
    }

    /// Reads the log for an answer, and writes a request when one is due.
    /// A departing chat makes no new one: it only waits for the last.
    fn come_back_into(&mut self, gid: &Blob, now: u64) -> Result<()> {
        let state = self.state()?;
        let live = chat_of(&state, gid.data()).is_some_and(|index| {
            state.chats[index].ready() && !state.chats[index].lost
        });
        if live {
            // the person joined by a new invitation
            return self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                give_up(conn, &mut state, gid.data())?;
                state.save(conn)
            });
        }
        if find(&state, gid)?.reads() {
            match self.read_answers(gid) {
                Ok(None) => {}
                Ok(Some(id)) => {
                    #[cfg(feature = "test-hooks")]
                    if self.stop_after_return {
                        return Err(anyhow!("stopped after the return"));
                    }
                    self.sync_chat(&id)?;
                    return self.settle_return(gid, now);
                }
                Err(error) if unauthorized(&error) => {
                    return self.refused(gid);
                }
                Err(error) => return Err(error),
            }
        }
        let state = self.state()?;
        let one = find(&state, gid)?;
        let departs = chat_of(&state, gid.data())
            .is_some_and(|index| state.chats[index].departing);
        if one.is_due(now) && !departs {
            let writes = one.log.write != Fixed([0; 32]);
            if !writes && !self.use_spare(gid)? {
                return self.refused(gid);
            }
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                make_ask(conn, &mut state, gid, now)?;
                state.save(conn)
            })?;
        }
        let mut sent = self.send_asks(gid);
        if sent.as_ref().is_err_and(unauthorized) && self.use_spare(gid)? {
            sent = self.send_asks(gid);
        }
        match sent {
            Err(error) if unauthorized(&error) => self.refused(gid),
            sent => sent,
        }
    }

    /// The log refused the tokens of a return. False when the return has
    /// no others.
    fn use_spare(&mut self, gid: &Blob) -> Result<bool> {
        if find(&*self.state()?, gid)?.spare.is_none() {
            return Ok(false);
        }
        let mut taken = false;
        self.change_returning(gid, |_, one| {
            taken = one.take_spare();
            Ok(())
        })?;
        Ok(taken)
    }

    /// The work after the join, each step with a sync of the chat.
    fn settle_return(&mut self, gid: &Blob, now: u64) -> Result<()> {
        // a step that loses the epoch goes again in the next pass
        for _ in 0..MAX_STEPS {
            let state = self.state()?;
            let mut all = state.returning.iter();
            if !all.any(|one| one.joined && one.gid == *gid) {
                return Ok(());
            }
            // a quiet chat does not take the write lock in each pass
            if next_step(&state, gid, now)? == Next::Wait {
                return Ok(());
            }
            let work = self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let work = settle(conn, &mut state, gid, now)?;
                if work != Work::None {
                    state.save(conn)?;
                }
                Ok(work)
            })?;
            match work {
                Work::None => return Ok(()),
                Work::Saved => {}
                Work::Started => {
                    let state = self.state()?;
                    let index = chat_of(&state, gid.data());
                    let index = index.ok_or_else(invalid)?;
                    self.sync_chat(&state.chats[index].id.clone())?;
                }
            }
        }
        Ok(())
    }

    /// The server took no request, or gave no log. It answers the same
    /// for a log that it does not know and for an old token, but no
    /// rotation changes the read token: a refused read means no log.
    fn refused(&mut self, gid: &Blob) -> Result<()> {
        let state = self.state()?;
        let one = find(&state, gid)?;
        let read = self.mailboxes.get(&state, one.gateway)?.request(
            Operation::Fetch {
                log: one.log.log.clone(),
                read: one.log.read.clone(),
                after: one.cursor,
                limit: 1,
            },
        );
        let found = match read {
            Ok(_) => ReturnState::NeedsInvitation,
            Err(error) if unauthorized(&error) => ReturnState::Gone,
            Err(error) => return Err(error),
        };
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let one = find_mut(&mut state, gid)?;
            one.state = found;
            let unsent = one.asks.extract_if(.., |ask| ask.seq.is_none());
            for ask in unsent.collect::<Vec<_>>() {
                forget_ask(conn, &state, &ask)?;
            }
            state.save(conn)
        })
    }

    /// Writes each request that the server does not have.
    fn send_asks(&mut self, gid: &Blob) -> Result<()> {
        let state = self.state()?;
        let one = find(&state, gid)?;
        for ask in &one.asks {
            let Some(record) = &ask.request else { continue };
            let sent = self.mailboxes.get(&state, one.gateway)?.request(
                Operation::Append {
                    log: one.log.log.clone(),
                    write: one.log.write.clone(),
                    record: record.clone(),
                    record_hash: None,
                },
            );
            let Reply::Appended { seq } = sent? else {
                return Err(anyhow!("unexpected service response"));
            };
            self.change_returning(gid, |_, one| {
                note_seq(one, &ask.leaf, seq);
                // these tokens are good, so the others are not
                one.spare = None;
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Reads the log after the cursor. The first good answer joins the
    /// chat and gives its ID; a bad one is skipped.
    fn read_answers(&mut self, gid: &Blob) -> Result<Option<String>> {
        loop {
            let state = self.state()?;
            let one = find(&state, gid)?;
            let (gateway, after) = (one.gateway, one.cursor);
            let log = &one.log.log;
            let kept = self.mailboxes.take_fetched(gateway, log, after);
            let reply = match kept {
                Some(reply) => reply,
                None => self.mailboxes.get(&state, gateway)?.request(
                    Operation::Fetch {
                        log: log.clone(),
                        read: one.log.read.clone(),
                        after,
                        limit: MAX_FETCH,
                    },
                )?,
            };
            let Reply::Records { records, .. } = reply else {
                return Err(anyhow!("unexpected service response"));
            };
            let Some(last) = records.last() else { return Ok(None) };
            let mut bad = Vec::new();
            let mut stored = Vec::new();
            for record in &records {
                let Some(payload) = &record.payload else { continue };
                // the reply to this append was lost
                let mut asks = one.asks.iter();
                let sent =
                    asks.find(|a| a.request.as_ref() == Some(payload));
                if let Some(ask) = sent {
                    stored.push((ask.leaf.clone(), record.seq));
                    continue;
                }
                let leaf = answer_leaf(payload.data());
                let own = |leaf: &MemberId| {
                    one.asks.iter().any(|ask| ask.leaf == *leaf)
                };
                let Some(leaf) = leaf.filter(own) else { continue };
                if self.take_answer(gid, gateway, &leaf, record)? {
                    let state = self.state()?;
                    let index = chat_of(&state, gid.data());
                    let index = index.ok_or_else(invalid)?;
                    return Ok(Some(state.chats[index].id.clone()));
                }
                bad.push(leaf);
            }
            self.change_returning(gid, |_, one| {
                for (leaf, seq) in &stored {
                    note_seq(one, leaf, *seq);
                }
                one.cursor = last.seq;
                for ask in &mut one.asks {
                    ask.over |= bad.contains(&ask.leaf);
                }
                Ok(())
            })?;
            if records.len() < MAX_FETCH as usize {
                return Ok(None);
            }
        }
    }

    /// Joins with the answer to `leaf` in this record. False when the
    /// answer is no good.
    fn take_answer(
        &mut self,
        gid: &Blob,
        gateway: GatewayId,
        leaf: &MemberId,
        record: &Record,
    ) -> Result<bool> {
        let payload = record.payload.as_ref().map_or(&[][..], Blob::data);
        let opened = self
            .vault
            .read(|conn| open_answer(conn, gid.data(), leaf, payload));
        let answer = match opened {
            Ok(Some(answer)) => answer,
            Err(error) if is_local(&error) => return Err(error),
            _ => return Ok(false),
        };
        let secret = &tree_object::SELF_SECRET;
        let tree = tree_object::tree_ref(answer.welcome.data(), secret);
        if let Some(tree) = tree {
            match self.fetch_tree(gateway, &tree) {
                Err(error) if error.is::<tree_object::TreeGone>() => {
                    return Ok(false);
                }
                fetched => fetched?,
            }
        }
        let joined = self.vault.transaction(|conn| {
            join(conn, gid, leaf, record.seq, &answer)
        });
        match joined {
            Ok(()) => Ok(true),
            Err(error) if is_local(&error) => Err(error),
            // the log can hold a better answer
            Err(_) => Ok(false),
        }
    }
}

/// The server has a request at `seq`. The first one starts the reading.
fn note_seq(one: &mut Returning, leaf: &MemberId, seq: u64) {
    if one.asks.len() == 1 {
        one.cursor = one.cursor.max(seq);
    }
    for ask in one.asks.iter_mut().filter(|ask| ask.leaf == *leaf) {
        ask.seq = Some(seq);
        ask.request = None;
    }
}

#[cfg(test)]
pub(super) mod tests;
