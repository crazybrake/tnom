//! The own data of a chat for the other own devices (stage 3b): own
//! names of peers, the chat name, verified marks, and the read marker.
//! The later record of the self log wins; the read marker only grows.

use super::state::*;
use super::transfer::{chat_of, ChatOffer, SelfApp, EVENT_VERSION};
use super::Client;
use crate::group::MemberId;
use anyhow::Result;
use im_wire::Blob;
use serde::{Deserialize, Deserializer, Serialize};

/// A local change that is not in the self log yet. No received record
/// is later than it.
pub(super) const PENDING: u64 = u64::MAX;
/// The most records that wait for a chat that is not on this device.
pub(super) const MAX_WAITING_DATA: usize = 512;
/// The most group IDs of chats that this device deleted, for which it
/// drops records.
const MAX_GONE: usize = 256;
/// A read marker goes when the person read nothing in the chat for
/// this many seconds.
pub(super) const READ_QUIET: u64 = 3;
/// The longest JSON of one `data` event; a longer change is split.
pub(super) const MAX_DATA: usize = 16 * 1024;

/// The changes of one chat. A missing field is no change; a null in
/// `label` or `verified`, or in a list entry, removes the value.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct ChatData {
    pub gid: Blob,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<(MemberId, Option<String>)>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub label: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub verified: Option<Option<Compared>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checked: Vec<(MemberId, Option<u64>)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<u64>,
}

impl ChatData {
    pub(super) fn new(gid: Blob) -> Self {
        Self {
            gid,
            aliases: Vec::new(),
            label: None,
            verified: None,
            checked: Vec::new(),
            read: None,
        }
    }
}

// A field that is present, also as null, is a change.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// The self log seq of the record that set each synced value of a
/// chat; `PENDING` for a local change that is not sent yet.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Synced {
    #[serde(default)]
    pub label: u64,
    #[serde(default)]
    pub verified: u64,
    #[serde(default)]
    pub aliases: Vec<(MemberId, u64)>,
    #[serde(default)]
    pub checked: Vec<(MemberId, u64)>,
}

// True when a record at `seq` is later than the one that set the slot;
// the slot then holds `seq`.
fn take(slot: &mut u64, seq: u64) -> bool {
    if seq <= *slot {
        return false;
    }
    *slot = seq;
    true
}

fn member_slot<'a>(
    slots: &'a mut Vec<(MemberId, u64)>,
    member: &MemberId,
) -> &'a mut u64 {
    let index = match slots.iter().position(|(known, _)| known == member) {
        Some(index) => index,
        None => {
            slots.push((member.clone(), 0));
            slots.len() - 1
        }
    };
    &mut slots[index].1
}

fn in_group(chat: &Chat, member: &MemberId) -> bool {
    chat.group_state
        .as_ref()
        .is_some_and(|group| group.roles.contains_key(member))
}

/// The most entries of one list for members that this device has not
/// seen in the group yet.
const MAX_UNSEEN: usize = 1024;

// A member that this device has not seen yet may still come: its id is
// its key, so a mark for it cannot fit another key. The list is bounded.
fn room<T>(
    chat: &Chat,
    list: &[(MemberId, T)],
    member: &MemberId,
) -> bool {
    if chat.group_state.is_none() {
        return false;
    }
    in_group(chat, member)
        || list.iter().any(|(known, _)| known == member)
        || list.len() < MAX_UNSEEN
}

fn valid_label(label: &str) -> bool {
    !label.trim().is_empty()
        && label.len() <= super::MAX_LABEL
        && !label.chars().any(super::unsafe_display_char)
}

/// Applies a received record at the self log `seq`. A record for a
/// chat that is not on this device waits for it.
pub(super) fn apply(state: &mut State, seq: u64, data: &ChatData) {
    let Some(index) = target(state, data.gid.data()) else {
        wait(state, seq, data);
        return;
    };
    apply_to(&mut state.chats[index], Some(seq), data);
}

/// Applies the own data in the offer of a new chat. It sets no seq, so
/// each later record wins over it.
pub(super) fn apply_offer(chat: &mut Chat, offer: &ChatOffer) {
    let Ok(gid) = Blob::new(chat.group.clone().unwrap_or_default()) else {
        return;
    };
    let mut data = ChatData::new(gid);
    data.verified = offer.verified.clone().map(Some);
    data.aliases = offer
        .aliases
        .iter()
        .map(|(member, name)| (member.clone(), Some(name.clone())))
        .collect();
    data.checked = offer
        .checked
        .iter()
        .map(|(member, at)| (member.clone(), Some(*at)))
        .collect();
    data.read = Some(offer.read_seq);
    apply_to(chat, None, &data);
}

// A record at `seq` takes a value when it is later than the one that
// set it; the snapshot of an offer (`None`) takes it and sets no seq.
fn apply_to(chat: &mut Chat, seq: Option<u64>, data: &ChatData) {
    let newer = |slot: &mut u64| seq.is_none_or(|seq| take(slot, seq));
    if let Some(label) = &data.label {
        let valid = label.as_deref().is_none_or(valid_label);
        if valid && newer(&mut chat.synced.label) {
            chat.label.clone_from(label);
        }
    }
    if let Some(verified) = &data.verified {
        let valid = verified.as_ref().is_none_or(|mark| {
            mark.own == chat.own
                && chat.peer.as_ref() == Some(&mark.peer)
                && chat.candidate.is_none()
        });
        if valid && newer(&mut chat.synced.verified) {
            chat.verified.clone_from(verified);
        }
    }
    for (member, alias) in &data.aliases {
        let valid = match alias {
            Some(name) => {
                crate::group::extension::valid_own_name(name)
                    && room(chat, &chat.aliases, member)
            }
            None => true,
        };
        if valid && newer(member_slot(&mut chat.synced.aliases, member)) {
            chat.aliases.retain(|(known, _)| known != member);
            if let Some(name) = alias {
                chat.aliases.push((member.clone(), name.clone()));
            }
        }
    }
    for (member, at) in &data.checked {
        let valid = at.is_none()
            || (room(chat, &chat.checked, member) && *member != chat.own);
        if valid && newer(member_slot(&mut chat.synced.checked, member)) {
            chat.checked.retain(|(known, _)| known != member);
            if let Some(at) = at {
                chat.checked.push((member.clone(), *at));
            }
        }
    }
    if let Some(read) = data.read {
        chat.mark_read_up_to(read);
        // The other devices have it: no echo of it goes back.
        chat.read_told = chat.read_told.max(read);
    }
}

/// Queues a change of the chat at `index` for the other own devices,
/// and marks its values as pending. A profile with one device queues
/// nothing.
pub(super) fn queue(
    state: &mut State,
    index: usize,
    fill: impl FnOnce(&mut ChatData),
) {
    if !linked(state) {
        return;
    }
    let Some(own) = state.own.as_mut() else { return };
    let chat = &mut state.chats[index];
    let Some(gid) = chat.group.clone().and_then(|g| Blob::new(g).ok())
    else {
        return;
    };
    let mut data = ChatData::new(gid);
    fill(&mut data);
    set_slots(&mut chat.synced, &data, |slot| *slot = PENDING);
    own.outbox.push(SelfApp::Data { version: EVENT_VERSION, data });
}

fn linked(state: &State) -> bool {
    state.own.as_ref().is_some_and(|own| {
        own.devices.as_ref().is_some_and(|list| list.leaves().len() >= 2)
    })
}

// The chats whose read marker should go now.
fn reads_due(state: &State, now: u64, all: bool) -> Vec<usize> {
    if !linked(state) {
        return Vec::new();
    }
    let due = |chat: &Chat| {
        chat.read_seq > chat.read_told
            && (all || now >= chat.read_at.saturating_add(READ_QUIET))
    };
    state
        .chats
        .iter()
        .enumerate()
        .filter(|(_, c)| due(c))
        .map(|(i, _)| i)
        .collect()
}

/// Queues a read record for each chat whose marker grew, after the
/// quiet time or at once (`all`). True when it queued one.
pub(super) fn queue_reads(state: &mut State, now: u64, all: bool) -> bool {
    let due = reads_due(state, now, all);
    for &index in &due {
        let read = state.chats[index].read_seq;
        queue(state, index, |data| data.read = Some(read));
        state.chats[index].read_told = read;
    }
    !due.is_empty()
}

// The own data of a chat as records of at most `MAX_DATA`: only the
// set values, no removal.
fn snapshot(chat: &Chat, gid: &Blob) -> Vec<ChatData> {
    let mut first = ChatData::new(gid.clone());
    first.label = chat.label.clone().map(Some);
    first.verified = chat.verified.clone().map(Some);
    first.read = (chat.read_seq > 0).then_some(chat.read_seq);
    let mut records = vec![first];
    let fits = |data: &ChatData| {
        let app =
            SelfApp::Data { version: EVENT_VERSION, data: data.clone() };
        serde_json::to_vec(&app).is_ok_and(|bytes| bytes.len() <= MAX_DATA)
    };
    for (member, name) in &chat.aliases {
        let last = records.last_mut().expect("one record");
        last.aliases.push((member.clone(), Some(name.clone())));
        if !fits(last) {
            let entry = last.aliases.pop().expect("pushed");
            let mut next = ChatData::new(gid.clone());
            next.aliases.push(entry);
            records.push(next);
        }
    }
    for (member, at) in &chat.checked {
        let last = records.last_mut().expect("one record");
        last.checked.push((member.clone(), Some(*at)));
        if !fits(last) {
            let entry = last.checked.pop().expect("pushed");
            let mut next = ChatData::new(gid.clone());
            next.checked.push(entry);
            records.push(next);
        }
    }
    records.retain(|data| !is_empty(data));
    records
}

fn is_empty(data: &ChatData) -> bool {
    data.label.is_none()
        && data.verified.is_none()
        && data.read.is_none()
        && data.aliases.is_empty()
        && data.checked.is_empty()
}

/// The first sync after the update to stage 3b: each chat sends the
/// values that this device holds, once. True when it changed the state.
pub(super) fn first_sync(state: &mut State) -> bool {
    let due = state.own.as_ref().is_some_and(|own| !own.data_sent);
    if !due || !linked(state) {
        return false;
    }
    for index in 0..state.chats.len() {
        let chat = &state.chats[index];
        let Some(gid) = chat.group.clone().and_then(|g| Blob::new(g).ok())
        else {
            continue;
        };
        for record in snapshot(chat, &gid) {
            queue(state, index, |data| *data = record);
        }
        let chat = &mut state.chats[index];
        chat.read_told = chat.read_seq;
    }
    if let Some(own) = state.own.as_mut() {
        own.data_sent = true;
    }
    true
}

impl Client {
    /// Sends the own data once after the update to stage 3b. A pass
    /// with nothing to send writes no state.
    pub(super) fn first_data_sync(&mut self) -> Result<()> {
        let state = self.state()?;
        let due = state.own.as_ref().is_some_and(|own| !own.data_sent);
        if !due || !linked(&state) {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if first_sync(&mut state) {
                state.save(conn)?;
            }
            Ok(())
        })
    }

    /// Queues the read markers that are due. A pass with none writes
    /// no state.
    pub(super) fn queue_reads(&mut self, all: bool) -> Result<()> {
        let now = now()?;
        if reads_due(&*self.state()?, now, all).is_empty() {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if queue_reads(&mut state, now, all) {
                state.save(conn)?;
            }
            Ok(())
        })
    }
}

// Runs `change` on the slot of each value that `data` holds.
fn set_slots(
    synced: &mut Synced,
    data: &ChatData,
    mut change: impl FnMut(&mut u64),
) {
    if data.label.is_some() {
        change(&mut synced.label);
    }
    if data.verified.is_some() {
        change(&mut synced.verified);
    }
    for (member, _) in &data.aliases {
        change(member_slot(&mut synced.aliases, member));
    }
    for (member, _) in &data.checked {
        change(member_slot(&mut synced.checked, member));
    }
}

/// The record left the outbox: appended at `seq`, or dropped for good
/// (`None`). A value that a later queued record holds stays pending.
fn settle(state: &mut State, data: &ChatData, seq: Option<u64>) {
    let Some(index) = target(state, data.gid.data()) else { return };
    let mut later = Synced::default();
    let queued = state.own.iter().flat_map(|own| &own.outbox);
    for app in queued {
        if let SelfApp::Data { data: next, .. } = app {
            if next.gid.data() == data.gid.data() {
                set_slots(&mut later, next, |slot| *slot = PENDING);
            }
        }
    }
    let value = seq.unwrap_or(0);
    let free = |slot: &mut u64, queued: bool| {
        if *slot == PENDING && !queued {
            *slot = value;
        }
    };
    let queued = |list: &[(MemberId, u64)], member: &MemberId| {
        list.iter().any(|(known, _)| known == member)
    };
    let synced = &mut state.chats[index].synced;
    if data.label.is_some() {
        free(&mut synced.label, later.label == PENDING);
    }
    if data.verified.is_some() {
        free(&mut synced.verified, later.verified == PENDING);
    }
    for (member, _) in &data.aliases {
        let later = queued(&later.aliases, member);
        free(member_slot(&mut synced.aliases, member), later);
    }
    for (member, _) in &data.checked {
        let later = queued(&later.checked, member);
        free(member_slot(&mut synced.checked, member), later);
    }
}

/// The record was appended at the self log `seq`.
pub(super) fn sent(state: &mut State, data: &ChatData, seq: u64) {
    settle(state, data, Some(seq));
}

/// The service refused the record for good: its values are free for
/// received records again.
pub(super) fn dropped(state: &mut State, data: &ChatData) {
    settle(state, data, None);
}

fn wait(state: &mut State, seq: u64, data: &ChatData) {
    let Some(own) = state.own.as_mut() else { return };
    if own.gone_data.iter().any(|gid| gid == data.gid.data()) {
        return;
    }
    own.waiting_data.push((seq, data.clone()));
    if own.waiting_data.len() > MAX_WAITING_DATA {
        own.waiting_data.remove(0);
    }
}

/// Applies the waiting records whose chat is on this device now.
pub(super) fn apply_waiting(state: &mut State) {
    let Some(own) = state.own.as_mut() else { return };
    if own.waiting_data.is_empty() {
        return;
    }
    let waiting = std::mem::take(&mut own.waiting_data);
    for (seq, data) in waiting {
        apply(state, seq, &data);
    }
}

/// This device deleted the chat: its records are dropped from now on.
pub(super) fn forget_chat(state: &mut State, gid: &[u8]) {
    drop_waiting(state, gid);
    let Some(own) = state.own.as_mut() else { return };
    if !own.gone_data.iter().any(|known| known == gid) {
        own.gone_data.push(gid.to_vec());
        if own.gone_data.len() > MAX_GONE {
            own.gone_data.remove(0);
        }
    }
}

// The chat that a record of `gid` is for: the open one first, because
// a closed chat of a removal and a new join share the group ID.
fn target(state: &State, gid: &[u8]) -> Option<usize> {
    let open = state.chats.iter().position(|chat| {
        chat.group.as_deref() == Some(gid)
            && !matches!(chat.stage, Stage::Closed)
    });
    open.or_else(|| chat_of(state, gid))
}

/// Drops the waiting records of a chat that the person left.
pub(super) fn drop_waiting(state: &mut State, gid: &[u8]) {
    if let Some(own) = state.own.as_mut() {
        own.waiting_data.retain(|(_, data)| data.gid.data() != gid);
    }
}

#[cfg(feature = "test-hooks")]
impl Client {
    /// Renames a chat with no record, as a build of before 3b did.
    pub fn rename_unsynced(&mut self, id: &str, name: &str) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            state.chats[index].label = Some(name.to_owned());
            state.save(conn)
        })
    }

    /// Verifies a direct chat with no record, as a build of before 3b.
    pub fn verify_unsynced(&mut self, id: &str, code: &str) -> Result<()> {
        self.verify(id.to_owned(), code)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.outbox
                    .retain(|app| !matches!(app, SelfApp::Data { .. }));
            }
            let index = state.chat_index(id)?;
            state.chats[index].synced = Synced::default();
            state.save(conn)
        })
    }

    /// Makes the profile look as one of before stage 3b.
    pub fn forget_data_sent(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.data_sent = false;
            }
            state.save(conn)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::{GroupKind, Role};
    use im_wire::Fixed;

    fn id(byte: u8) -> MemberId {
        MemberId(Fixed([byte; 32]))
    }

    fn gid(byte: u8) -> Blob {
        Blob::new(vec![byte; 32]).unwrap()
    }

    // A direct chat (gid 1) with peer 2, and a group (gid 3) with the
    // own member 1 and member 4.
    fn state() -> State {
        let mut direct = Chat::new(id(1), Stage::Ready, 0).unwrap();
        direct.group = Some(vec![1; 32]);
        direct.peer = Some(id(2));
        let mut group = Chat::new(id(1), Stage::Ready, 0).unwrap();
        group.group = Some(vec![3; 32]);
        group.kind = GroupKind::Group;
        let mut group_state = crate::group::GroupState::direct(
            Fixed([4; 32]),
            Fixed([5; 32]),
            Fixed([6; 32]),
        );
        group_state.roles.insert(id(1), Role::Owner);
        group_state.roles.insert(id(4), Role::Member);
        group.group_state = Some(group_state);
        State {
            gateways: Vec::new(),
            chats: vec![direct, group],
            outbox: Vec::new(),
            last_chat: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
            own: Some(OwnDevices {
                gid: Some(vec![9; 16]),
                leaf: id(9),
                gateway: 0,
                log: None,
                manage: None,
                paid: false,
                cursor: 0,
                devices: None,
                offer: None,
                joining: None,
                pending: None,
                transfer: Vec::new(),
                arrivals: Vec::new(),
                outbox: Vec::new(),
                adopts: Vec::new(),
                waiting_data: Vec::new(),
                data_sent: false,
                gone_data: Vec::new(),
                history_asks: Vec::new(),
                history_out: Vec::new(),
                history_done: Vec::new(),
                history_in: None,
                history_asked: false,
                bindings: Vec::new(),
                leaves_sent: Vec::new(),
                removing: Vec::new(),
                sweep: Vec::new(),
                tokens_told: Vec::new(),
                rotation: None,
                returned: Vec::new(),
                tokens_unsent: false,
                tokens_seq: 0,
                skipped_tokens: None,
                self_refusals: 0,
                removal_lost: None,
            }),
        }
    }

    fn label(name: Option<&str>) -> ChatData {
        let mut data = ChatData::new(gid(1));
        data.label = Some(name.map(str::to_owned));
        data
    }

    #[test]
    fn a_later_record_wins() {
        let mut state = state();
        apply(&mut state, 5, &label(Some("a")));
        apply(&mut state, 9, &label(Some("b")));
        assert_eq!(state.chats[0].label.as_deref(), Some("b"));
        apply(&mut state, 7, &label(Some("c")));
        assert_eq!(state.chats[0].label.as_deref(), Some("b"));
    }

    #[test]
    fn a_pending_local_value_is_kept() {
        let mut state = state();
        state.chats[0].label = Some("mine".into());
        state.chats[0].synced.label = PENDING;
        apply(&mut state, 9, &label(Some("x")));
        assert_eq!(state.chats[0].label.as_deref(), Some("mine"));
    }

    fn verified(own: u8, peer: u8) -> ChatData {
        let mut data = ChatData::new(gid(1));
        data.verified =
            Some(Some(Compared { own: id(own), peer: id(peer), at: 7 }));
        data
    }

    #[test]
    fn a_mark_for_other_keys_is_dropped() {
        let mut state = state();
        apply(&mut state, 2, &verified(1, 5));
        assert!(state.chats[0].verified.is_none());
        apply(&mut state, 3, &verified(1, 2));
        assert!(state.chats[0].verified.is_some());
        let mut state = self::state();
        state.chats[0].candidate = Some(Fixed([6; 32]));
        apply(&mut state, 3, &verified(1, 2));
        assert!(state.chats[0].verified.is_none());
    }

    fn checked(member: u8, at: Option<u64>) -> ChatData {
        let mut data = ChatData::new(gid(3));
        data.checked = vec![(id(member), at)];
        data
    }

    #[test]
    fn a_check_of_a_member_not_seen_yet_is_kept() {
        let mut state = state();
        apply(&mut state, 2, &checked(1, Some(1)));
        assert!(state.chats[1].checked.is_empty());
        apply(&mut state, 3, &checked(5, Some(1)));
        assert_eq!(state.chats[1].checked, vec![(id(5), 1)]);
        apply(&mut state, 4, &checked(4, Some(1)));
        apply(&mut state, 5, &checked(4, None));
        assert_eq!(state.chats[1].checked, vec![(id(5), 1)]);
    }

    fn alias(name: Option<&str>) -> ChatData {
        let mut data = ChatData::new(gid(3));
        data.aliases = vec![(id(4), name.map(str::to_owned))];
        data
    }

    #[test]
    fn an_alias_of_a_member_not_seen_yet_is_kept() {
        let mut state = state();
        let mut data = ChatData::new(gid(3));
        data.aliases = vec![(id(5), Some("New".into()))];
        apply(&mut state, 2, &data);
        assert_eq!(state.chats[1].aliases, vec![(id(5), "New".into())]);
    }

    #[test]
    fn a_null_removes_an_alias() {
        let mut state = state();
        apply(&mut state, 2, &alias(Some("Ann")));
        assert_eq!(state.chats[1].aliases, vec![(id(4), "Ann".into())]);
        apply(&mut state, 3, &alias(None));
        assert!(state.chats[1].aliases.is_empty());
    }

    fn read(seq: u64) -> ChatData {
        let mut data = ChatData::new(gid(1));
        data.read = Some(seq);
        data
    }

    #[test]
    fn a_read_only_grows() {
        let mut state = state();
        apply(&mut state, 2, &read(9));
        apply(&mut state, 3, &read(7));
        assert_eq!(state.chats[0].read_seq, 9);
    }

    fn unknown(seq: u64) -> ChatData {
        let mut data = ChatData::new(gid(8));
        data.read = Some(seq);
        data
    }

    fn add_unknown_chat(state: &mut State) {
        let mut chat = Chat::new(id(1), Stage::Ready, 0).unwrap();
        chat.group = Some(vec![8; 32]);
        state.chats.push(chat);
    }

    #[test]
    fn data_for_an_unknown_chat_waits() {
        let mut state = state();
        apply(&mut state, 2, &unknown(6));
        assert_eq!(state.own.as_ref().unwrap().waiting_data.len(), 1);
        add_unknown_chat(&mut state);
        apply_waiting(&mut state);
        assert_eq!(state.chats[2].read_seq, 6);
        assert!(state.own.as_ref().unwrap().waiting_data.is_empty());
    }

    #[test]
    fn a_left_chat_drops_its_waiting_data() {
        let mut state = state();
        apply(&mut state, 2, &unknown(6));
        drop_waiting(&mut state, &[8; 32]);
        assert!(state.own.as_ref().unwrap().waiting_data.is_empty());
    }

    #[test]
    fn a_record_for_a_deleted_chat_is_dropped() {
        let mut state = state();
        apply(&mut state, 2, &unknown(6));
        forget_chat(&mut state, &[8; 32]);
        apply(&mut state, 3, &unknown(7));
        assert!(state.own.as_ref().unwrap().waiting_data.is_empty());
    }

    // A closed chat of a removal before the open chat of a new join.
    fn rejoined() -> State {
        let mut state = linked();
        let mut closed = state.chats[1].clone();
        closed.stage = Stage::Closed;
        state.chats.insert(0, closed);
        state
    }

    #[test]
    fn the_open_chat_of_a_shared_gid_takes_the_record() {
        let mut state = rejoined();
        apply(&mut state, 2, &alias(Some("Ann")));
        assert_eq!(state.chats[2].aliases, vec![(id(4), "Ann".into())]);
        assert!(state.chats[0].aliases.is_empty());
    }

    #[test]
    fn a_sent_record_settles_the_open_chat_of_a_shared_gid() {
        let mut state = rejoined();
        queue(&mut state, 2, |data| data.label = Some(Some("x".into())));
        send_first(&mut state, Some(5));
        assert_eq!(state.chats[2].synced.label, 5);
    }

    #[test]
    fn the_waiting_list_keeps_the_newest() {
        let mut state = state();
        for seq in 0..=MAX_WAITING_DATA as u64 {
            apply(&mut state, seq + 1, &unknown(seq));
        }
        let waiting = &state.own.as_ref().unwrap().waiting_data;
        assert_eq!(waiting.len(), MAX_WAITING_DATA);
        assert_eq!(waiting[0].0, 2);
    }

    fn linked() -> State {
        use crate::group::{DeviceEntry, SelfState};
        let mut state = state();
        let entry = |byte| DeviceEntry {
            leaf: id(byte),
            name: "d".into(),
            added_at: 0,
        };
        state.own.as_mut().unwrap().devices = Some(SelfState {
            devices: vec![entry(9), entry(10)],
            primary: id(9),
        });
        state
    }

    fn rename(state: &mut State, name: &str) {
        state.chats[0].label = Some(name.into());
        queue(state, 0, |data| data.label = Some(Some(name.into())));
    }

    // The first waiting event leaves the outbox, as the flush does it.
    fn send_first(state: &mut State, seq: Option<u64>) {
        let own = state.own.as_mut().unwrap();
        let SelfApp::Data { data, .. } = own.outbox.remove(0) else {
            panic!("not data")
        };
        match seq {
            Some(seq) => sent(state, &data, seq),
            None => dropped(state, &data),
        }
    }

    #[test]
    fn a_local_change_wins_over_an_older_received_one() {
        let mut state = linked();
        rename(&mut state, "mine");
        apply(&mut state, 5, &label(Some("x")));
        assert_eq!(state.chats[0].label.as_deref(), Some("mine"));
        send_first(&mut state, Some(8));
        apply(&mut state, 7, &label(Some("x")));
        assert_eq!(state.chats[0].label.as_deref(), Some("mine"));
        apply(&mut state, 9, &label(Some("y")));
        assert_eq!(state.chats[0].label.as_deref(), Some("y"));
    }

    #[test]
    fn a_dropped_record_frees_its_values() {
        let mut state = linked();
        rename(&mut state, "mine");
        send_first(&mut state, None);
        apply(&mut state, 3, &label(Some("x")));
        assert_eq!(state.chats[0].label.as_deref(), Some("x"));
    }

    #[test]
    fn a_second_local_change_stays_pending_after_the_first_is_sent() {
        let mut state = linked();
        rename(&mut state, "one");
        rename(&mut state, "two");
        send_first(&mut state, Some(8));
        apply(&mut state, 9, &label(Some("x")));
        assert_eq!(state.chats[0].label.as_deref(), Some("two"));
        send_first(&mut state, Some(10));
        assert_eq!(state.chats[0].synced.label, 10);
    }

    #[test]
    fn a_profile_with_one_device_queues_nothing() {
        let mut state = state();
        rename(&mut state, "mine");
        assert!(state.own.as_ref().unwrap().outbox.is_empty());
        assert_eq!(state.chats[0].synced.label, 0);
    }

    #[test]
    fn a_received_read_is_not_sent_back() {
        let mut state = linked();
        apply(&mut state, 2, &read(9));
        assert!(!queue_reads(&mut state, u64::MAX / 2, true));
        assert!(state.own.as_ref().unwrap().outbox.is_empty());
    }

    #[test]
    fn an_older_received_read_keeps_the_own_one_to_send() {
        let mut state = linked();
        state.chats[0].read_seq = 12;
        apply(&mut state, 2, &read(9));
        assert!(queue_reads(&mut state, u64::MAX / 2, true));
    }

    #[test]
    fn a_large_first_sync_splits_into_records() {
        let mut state = linked();
        let names: Vec<(MemberId, String)> = (0..200u8)
            .map(|n| (MemberId(Fixed([n; 32])), format!("{n:0>128}")))
            .collect();
        state.chats[1].aliases.clone_from(&names);
        state.chats[1].label = Some("Team".into());
        assert!(first_sync(&mut state));
        let own = state.own.as_ref().unwrap();
        assert!(own.data_sent);
        let mut seen = Vec::new();
        let mut records = 0;
        for app in &own.outbox {
            let SelfApp::Data { data, .. } = app else { panic!() };
            assert!(serde_json::to_vec(app).unwrap().len() <= MAX_DATA);
            if data.gid.data() == [3; 32] {
                records += 1;
                for (member, name) in &data.aliases {
                    seen.push((member.clone(), name.clone().unwrap()));
                }
            }
        }
        assert!(records > 1);
        assert_eq!(seen, names);
        assert!(!first_sync(&mut state));
    }

    #[test]
    fn the_first_sync_sends_no_removal() {
        let mut state = linked();
        assert!(first_sync(&mut state));
        for app in &state.own.as_ref().unwrap().outbox {
            let SelfApp::Data { data, .. } = app else { panic!() };
            assert!(data.label.is_none() && data.verified.is_none());
        }
    }

    #[test]
    fn a_null_label_is_a_change_and_a_missing_one_is_not() {
        let bytes = serde_json::to_vec(&label(None)).unwrap();
        let back: ChatData = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back.label, Some(None));
        let none = serde_json::to_vec(&ChatData::new(gid(1))).unwrap();
        let back: ChatData = serde_json::from_slice(&none).unwrap();
        assert!(back.label.is_none());
    }
}
