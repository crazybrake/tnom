//! The own data of a chat for the other own devices (stage 3b): own
//! names of peers, the chat name, verified marks, and the read marker.
//! The later record of the self log wins; the read marker only grows.

use super::state::*;
use super::transfer::chat_of;
use crate::group::MemberId;
use im_wire::Blob;
use serde::{Deserialize, Deserializer, Serialize};

/// A local change that is not in the self log yet. No received record
/// is later than it.
pub(super) const PENDING: u64 = u64::MAX;
/// The most records that wait for a chat that is not on this device.
pub(super) const MAX_WAITING_DATA: usize = 512;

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

fn valid_label(label: &str) -> bool {
    !label.trim().is_empty()
        && label.len() <= super::MAX_LABEL
        && !label.chars().any(super::unsafe_display_char)
}

/// Applies a received record at the self log `seq`. A record for a
/// chat that is not on this device waits for it.
pub(super) fn apply(state: &mut State, seq: u64, data: &ChatData) {
    let Some(index) = chat_of(state, data.gid.data()) else {
        wait(state, seq, data);
        return;
    };
    let chat = &mut state.chats[index];
    if let Some(label) = &data.label {
        let valid = label.as_deref().is_none_or(valid_label);
        if valid && take(&mut chat.synced.label, seq) {
            chat.label.clone_from(label);
        }
    }
    if let Some(verified) = &data.verified {
        let valid = verified.as_ref().is_none_or(|mark| {
            mark.own == chat.own
                && chat.peer.as_ref() == Some(&mark.peer)
                && chat.candidate.is_none()
        });
        if valid && take(&mut chat.synced.verified, seq) {
            chat.verified.clone_from(verified);
        }
    }
    for (member, alias) in &data.aliases {
        let valid = match alias {
            Some(name) => {
                crate::group::extension::valid_own_name(name)
                    && in_group(chat, member)
            }
            None => true,
        };
        if valid
            && take(member_slot(&mut chat.synced.aliases, member), seq)
        {
            chat.aliases.retain(|(known, _)| known != member);
            if let Some(name) = alias {
                chat.aliases.push((member.clone(), name.clone()));
            }
        }
    }
    for (member, at) in &data.checked {
        let valid = at.is_none()
            || (in_group(chat, member) && *member != chat.own);
        if valid
            && take(member_slot(&mut chat.synced.checked, member), seq)
        {
            chat.checked.retain(|(known, _)| known != member);
            if let Some(at) = at {
                chat.checked.push((member.clone(), *at));
            }
        }
    }
    if let Some(read) = data.read {
        chat.mark_read_up_to(read);
    }
}

fn wait(state: &mut State, seq: u64, data: &ChatData) {
    let Some(own) = state.own.as_mut() else { return };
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

/// Drops the waiting records of a chat that the person left.
pub(super) fn drop_waiting(state: &mut State, gid: &[u8]) {
    if let Some(own) = state.own.as_mut() {
        own.waiting_data.retain(|(_, data)| data.gid.data() != gid);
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
    fn a_check_of_a_member_not_in_the_group_is_dropped() {
        let mut state = state();
        apply(&mut state, 2, &checked(5, Some(1)));
        apply(&mut state, 3, &checked(1, Some(1)));
        assert!(state.chats[1].checked.is_empty());
        apply(&mut state, 4, &checked(4, Some(1)));
        assert_eq!(state.chats[1].checked, vec![(id(4), 1)]);
        apply(&mut state, 5, &checked(4, None));
        assert!(state.chats[1].checked.is_empty());
    }

    fn alias(name: Option<&str>) -> ChatData {
        let mut data = ChatData::new(gid(3));
        data.aliases = vec![(id(4), name.map(str::to_owned))];
        data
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
    fn the_waiting_list_keeps_the_newest() {
        let mut state = state();
        for seq in 0..=MAX_WAITING_DATA as u64 {
            apply(&mut state, seq + 1, &unknown(seq));
        }
        let waiting = &state.own.as_ref().unwrap().waiting_data;
        assert_eq!(waiting.len(), MAX_WAITING_DATA);
        assert_eq!(waiting[0].0, 2);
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
