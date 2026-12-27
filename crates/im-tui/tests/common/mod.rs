#![allow(dead_code)]

use im_app::state::AppState;
use im_app::worker::Event;
use im_core::client::{
    ChatView, Delivery, MessageView, Setup, Snapshot, Verification,
};
use im_tui::view::{draw, UiState};
use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};
use std::path::PathBuf;

pub const WIDTHS: [u16; 3] = [40, 80, 120];

pub fn message(
    text: &str,
    outgoing: bool,
    delivery: Delivery,
) -> MessageView {
    MessageView {
        id: text.into(),
        outgoing,
        text: text.into(),
        timestamp: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        delivery,
        sender: None,
        deleted: false,
        can_delete: outgoing,
        event: None,
        sender_own_name: None,
        sender_clash: false,
        sender_id: None,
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
        verification_code: "11111 22222 33333".into(),
        messages: Vec::new(),
        draft: String::new(),
        problem: None,
        unread: 0,
        first_unread: None,
        kind: im_core::group::GroupKind::Direct,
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
        rights: im_core::group::Rights(0),
        admin_rights: im_core::group::Rights(0),
        history_differs: false,
        own_name: None,
        gateway: String::new(),
    }
}

pub fn snapshot(chats: Vec<ChatView>) -> Snapshot {
    Snapshot {
        has_self: true,
        has_access: true,
        chats,
        own_label: "id 00000000".into(),
        server: "127.0.0.1:7443".into(),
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
    }
}

pub fn open(chats: Vec<ChatView>) -> (AppState, UiState) {
    let mut state =
        AppState::new(false, PathBuf::from("/p/default"), false);
    state.apply(Event::Ready(snapshot(chats)));
    state.notice = None;
    (state, UiState::new(true))
}

pub fn draw_buffer(
    width: u16,
    height: u16,
    state: &AppState,
    ui: &mut UiState,
) -> Buffer {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, state, ui)).unwrap();
    terminal.backend().buffer().clone()
}

// Wide characters take two cells. The second cell is empty in the buffer.
pub fn screen(
    width: u16,
    height: u16,
    state: &AppState,
    ui: &mut UiState,
) -> Vec<String> {
    let buffer = draw_buffer(width, height, state, ui);
    let mut lines = Vec::new();
    for y in 0..height {
        let mut line = String::new();
        let mut skip = 0;
        for x in 0..width {
            let symbol = buffer[(x, y)].symbol();
            if skip > 0 {
                skip -= 1;
                continue;
            }
            line.push_str(symbol);
            skip = unicode_width::UnicodeWidthStr::width(symbol)
                .saturating_sub(1);
        }
        lines.push(line);
    }
    lines
}
