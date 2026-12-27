//! Chat values for the model tests.
use im_app::state::AppState;
use im_app::worker::Event;
use im_core::client::MemberView;
use im_core::client::{
    ChatView, Delivery, MessageView, Setup, Snapshot, Verification,
};
use im_core::group::{GroupKind, MemberId, Rights, Role};
use std::path::PathBuf;

pub fn request(name: &str) -> im_core::client::RequestView {
    im_core::client::RequestView {
        name: name.into(),
        note: None,
        code: [0; 12],
    }
}

pub fn gateway(id: u32, name: &str) -> im_core::client::GatewayView {
    im_core::client::GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([id as u8; 32]),
        alias: None,
        remove_problem: None,
        id,
        name: name.into(),
        endpoint: String::new(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: Some((1, 0)),
        invite_delayed: false,
        self_group: id == 1,
    }
}

pub fn chat(id: &str, label: &str) -> ChatView {
    ChatView {
        restored: false,
        saved: false,
        id: id.into(),
        label: label.into(),
        setup: Setup::Ready,
        verification: Verification::Verified,
        verification_code: "1111".into(),
        messages: Vec::new(),
        draft: String::new(),
        problem: None,
        unread: 0,
        first_unread: None,
        kind: GroupKind::Direct,
        members: Vec::new(),
        title: String::new(),
        role: None,
        requests: Vec::new(),
        request_code: None,
        invites: Vec::new(),
        can_create: true,
        asks: Vec::new(),
        peer_access: None,
        return_waits: Vec::new(),
        returning: None,
        unproved: None,
        rights: Rights(0),
        admin_rights: Rights(0),
        history_differs: false,
        own_name: None,
        gateway: String::new(),
    }
}

pub fn group(id: &str, label: &str, rights: u8) -> ChatView {
    ChatView {
        saved: false,
        kind: GroupKind::Group,
        rights: Rights(rights),
        ..chat(id, label)
    }
}

pub fn message(id: &str, text: &str, outgoing: bool) -> MessageView {
    MessageView {
        id: id.into(),
        outgoing,
        text: text.into(),
        timestamp: 0,
        delivery: Delivery::Queued,
        sender: None,
        sender_own_name: None,
        sender_clash: false,
        sender_id: None,
        deleted: false,
        can_delete: outgoing,
        event: None,
    }
}

pub fn state(chats: Vec<ChatView>) -> AppState {
    let mut state = AppState::new(false, PathBuf::from("/p"), false);
    state.apply(Event::Ready(Snapshot {
        has_self: true,
        has_access: true,
        chats,
        own_label: String::new(),
        server: String::new(),
        gateways: Vec::new(),
        last_chat: None,
        code_warning: true,
        devices: Vec::new(),
        link: None,
        link_sas: None,
        removed: false,
        self_log_closed: false,
        removal_lost: None,
        returning: 0,
        replaced: false,
        guide: None,
        returns: Vec::new(),
        transfers: Vec::new(),
        history: None,
    }));
    state.connection_pending = false;
    state
}

pub fn member(n: u8, name: &str) -> MemberView {
    MemberView {
        id: MemberId(im_wire::Fixed([n; 32])),
        name: name.into(),
        own_name: None,
        alias: None,
        name_clash: false,
        role: Role::Member,
        verified: false,
        own: false,
        code: String::new(),
        devices: 1,
        access: true,
    }
}
