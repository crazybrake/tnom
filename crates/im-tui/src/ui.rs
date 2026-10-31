use anyhow::Result;
use im_app::worker::{self, Command, Event};
use im_core::client::{ChatId, ChatView, Setup, Snapshot, Verification};
use im_tui::setup::Wizard;
use im_tui::{
    clean_text, erase_last, history_page, message_lines, tail_text,
    verification_visible, wrap_text, HistoryMessage, HistoryPage,
};
use ncurses::*;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::mpsc::{Receiver, SyncSender, TrySendError},
};
use zeroize::Zeroizing;

struct Terminal;

impl Terminal {
    fn start() -> Self {
        // The locale name is a live NUL-terminated string.
        unsafe {
            libc::setlocale(libc::LC_ALL, c"".as_ptr());
        }
        initscr();
        raw();
        noecho();
        keypad(stdscr(), true);
        set_escdelay(25);
        curs_set(CURSOR_VISIBILITY::CURSOR_INVISIBLE);
        Self
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        endwin();
    }
}

enum Screen {
    Chats,
    Conversation(ChatId),
    Import(Zeroizing<String>),
    Invitation { text: Zeroizing<String>, scroll: usize },
    Verification { chat: ChatId, code: String },
}

enum Key {
    Text(char),
    Enter,
    Escape,
    Backspace,
    Up,
    Down,
    PageUp,
    PageDown,
    Exit,
    Resize,
    Verify,
}

fn read_key() -> Option<Key> {
    match get_wch()? {
        WchResult::Char(10 | 13) => Some(Key::Enter),
        WchResult::Char(27) => Some(Key::Escape),
        WchResult::Char(8 | 127) => Some(Key::Backspace),
        WchResult::Char(3 | 4) => Some(Key::Exit),
        WchResult::Char(22) => Some(Key::Verify),
        WchResult::Char(code) => char::from_u32(code)
            .filter(|character| !character.is_control())
            .map(Key::Text),
        WchResult::KeyCode(KEY_ENTER) => Some(Key::Enter),
        WchResult::KeyCode(KEY_BACKSPACE) => Some(Key::Backspace),
        WchResult::KeyCode(KEY_UP) => Some(Key::Up),
        WchResult::KeyCode(KEY_DOWN) => Some(Key::Down),
        WchResult::KeyCode(KEY_PPAGE) => Some(Key::PageUp),
        WchResult::KeyCode(KEY_NPAGE) => Some(Key::PageDown),
        WchResult::KeyCode(KEY_RESIZE) => Some(Key::Resize),
        _ => None,
    }
}

struct App {
    profile: PathBuf,
    commands: SyncSender<Command>,
    events: Receiver<Event>,
    wizard: Option<Wizard>,
    snapshot: Option<Snapshot>,
    screen: Screen,
    selected: usize,
    online: Option<bool>,
    note: &'static str,
    drafts: BTreeMap<ChatId, Zeroizing<String>>,
    pending_drafts: BTreeMap<ChatId, Zeroizing<String>>,
    history_scroll: BTreeMap<ChatId, usize>,
    action_pending: bool,
    closing: bool,
    quit_sent: bool,
    stopped: bool,
    width: usize,
    rows: usize,
}

impl App {
    fn new(profile: PathBuf) -> Result<Self> {
        let first = !profile.try_exists()?;
        let (commands, events) = worker::spawn()?;
        Ok(Self {
            profile,
            commands,
            events,
            wizard: Some(Wizard::new(first)),
            snapshot: None,
            screen: Screen::Chats,
            selected: 0,
            online: None,
            note: "",
            drafts: BTreeMap::new(),
            pending_drafts: BTreeMap::new(),
            history_scroll: BTreeMap::new(),
            action_pending: false,
            closing: false,
            quit_sent: false,
            stopped: false,
            width: 0,
            rows: 0,
        })
    }

    fn queue(&mut self, command: Command) -> bool {
        match self.commands.try_send(command) {
            Ok(()) => true,
            Err(_) => {
                self.note = "Worker busy; retry shortly";
                false
            }
        }
    }

    fn chat(&self, id: &str) -> Option<&ChatView> {
        self.snapshot.as_ref()?.chats.iter().find(|chat| chat.id == id)
    }

    fn selected_chat(&self) -> Option<ChatId> {
        self.snapshot
            .as_ref()?
            .chats
            .get(self.selected)
            .map(|chat| chat.id.clone())
    }

    fn adopt(&mut self, snapshot: Snapshot) {
        for chat in &snapshot.chats {
            let offset =
                self.history_scroll.get(&chat.id).copied().unwrap_or(0);
            if offset > 0 {
                let previous = self
                    .chat(&chat.id)
                    .map_or(0, |old| old.messages.len());
                let added: usize = chat
                    .messages
                    .iter()
                    .skip(previous)
                    .map(|message| {
                        message_lines(
                            HistoryMessage {
                                outgoing: message.outgoing,
                                delivery: message.delivery,
                                text: &message.text,
                            },
                            self.width,
                        )
                        .len()
                    })
                    .sum();
                self.history_scroll
                    .insert(chat.id.clone(), offset.saturating_add(added));
            }
            self.drafts
                .entry(chat.id.clone())
                .or_insert_with(|| Zeroizing::new(chat.draft.clone()));
        }
        self.selected =
            self.selected.min(snapshot.chats.len().saturating_sub(1));
        self.snapshot = Some(snapshot);
    }

    fn events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::NeedsSetup => {
                    self.wizard = Some(Wizard::incomplete());
                    self.note = "Complete the service setup";
                }
                Event::Ready(snapshot) => {
                    self.wizard = None;
                    self.adopt(snapshot);
                    self.note = "Profile unlocked";
                }
                Event::Update(snapshot, online) => {
                    self.adopt(snapshot);
                    self.online = Some(online);
                }
                Event::Invitation(text, snapshot) => {
                    self.adopt(snapshot);
                    self.screen = Screen::Invitation { text, scroll: 0 };
                    self.action_pending = false;
                    self.note = "Invitation created";
                }
                Event::Imported(chat, snapshot) => {
                    self.adopt(snapshot);
                    self.screen = Screen::Conversation(chat);
                    self.action_pending = false;
                    self.note = "Invitation imported; setup pending";
                }
                Event::Sent(chat, text, snapshot) => {
                    self.history_scroll.insert(chat.clone(), 0);
                    if self.drafts.get(&chat).is_some_and(|draft| {
                        draft.as_str() == text.as_str()
                    }) {
                        self.drafts
                            .insert(chat, Zeroizing::new(String::new()));
                    }
                    self.adopt(snapshot);
                    self.action_pending = false;
                    self.note = "Message encrypted and queued";
                }
                Event::Verified(snapshot) => {
                    let target = match &self.screen {
                        Screen::Verification { chat, .. } => {
                            Some(chat.clone())
                        }
                        _ => None,
                    };
                    self.adopt(snapshot);
                    if let Some(chat) = target {
                        self.screen = Screen::Conversation(chat);
                    }
                    self.action_pending = false;
                    self.note = "Displayed identity code verified locally";
                }
                Event::Failed(startup, message) => {
                    if startup {
                        self.wizard =
                            Some(Wizard::new(!self.profile.exists()));
                    }
                    self.action_pending = false;
                    self.note = message;
                }
                Event::Renamed(snapshot) | Event::Read(snapshot) => {
                    self.adopt(snapshot);
                }
                Event::Stopped => self.stopped = true,
            }
        }
    }

    fn flush_drafts(&mut self) {
        let Some(chat) = self.pending_drafts.keys().next().cloned() else {
            return;
        };
        self.flush_draft(&chat);
    }

    fn flush_draft(&mut self, chat: &str) -> bool {
        if let Some(text) = self.pending_drafts.remove(chat) {
            match self.commands.try_send(Command::Draft(chat.into(), text))
            {
                Ok(()) => {}
                Err(TrySendError::Full(Command::Draft(chat, text))) => {
                    self.pending_drafts.insert(chat, text);
                    return false;
                }
                Err(_) => {
                    self.note = "Profile worker unavailable";
                    return false;
                }
            }
        }
        true
    }

    fn verification(&mut self, id: ChatId) {
        if let Some(chat) = self.chat(&id) {
            self.screen = Screen::Verification {
                chat: id,
                code: chat.verification_code.clone(),
            };
        }
    }

    fn key(&mut self, key: Key) {
        if matches!(key, Key::Exit) {
            self.closing = true;
        }
        if self.closing || matches!(key, Key::Resize) {
            return;
        }
        if let Some(wizard) = self.wizard.as_mut() {
            match key {
                Key::Text(character) if wizard.input.len() < 1024 => {
                    wizard.input.push(character);
                }
                Key::Backspace => erase_last(&mut wizard.input),
                Key::Enter => match wizard.submit(&self.profile) {
                    Ok(Some(command)) => {
                        if self.queue(command) {
                            self.wizard = None;
                            self.note = "Opening encrypted profile...";
                        }
                    }
                    Ok(None) => self.note = "",
                    Err(message) => self.note = message,
                },
                _ => {}
            }
            return;
        }
        if self.snapshot.is_none() {
            return;
        }
        match &mut self.screen {
            Screen::Chats => match key {
                Key::Text('q') => self.closing = true,
                Key::Up => self.selected = self.selected.saturating_sub(1),
                Key::Down => {
                    let length = self
                        .snapshot
                        .as_ref()
                        .map_or(0, |snapshot| snapshot.chats.len());
                    self.selected =
                        (self.selected + 1).min(length.saturating_sub(1));
                }
                Key::Text('n') => {
                    self.screen =
                        Screen::Import(Zeroizing::new(String::new()))
                }
                Key::Text('i') if !self.action_pending => {
                    self.action_pending =
                        self.queue(Command::CreateInvite);
                    self.note = "Creating invitation...";
                }
                Key::Enter => {
                    if let Some(id) = self.selected_chat() {
                        self.screen = Screen::Conversation(id);
                    }
                }
                Key::Text('v') => {
                    if let Some(id) = self.selected_chat() {
                        self.verification(id);
                    }
                }
                _ => {}
            },
            Screen::Conversation(id) => {
                let id = id.clone();
                self.conversation_key(id, key);
            }
            Screen::Import(text) => match key {
                Key::Escape => self.screen = Screen::Chats,
                Key::Text(character)
                    if text.len() < 65536 && character.is_ascii() =>
                {
                    text.push(character);
                }
                Key::Backspace => erase_last(text),
                Key::Enter if !self.action_pending => {
                    let text = Zeroizing::new(text.to_string());
                    self.action_pending =
                        self.queue(Command::Import(text));
                    self.note = "Importing invitation...";
                }
                _ => {}
            },
            Screen::Invitation { scroll, .. } => match key {
                Key::Escape => self.screen = Screen::Chats,
                Key::Up => *scroll = scroll.saturating_sub(1),
                Key::Down => *scroll = scroll.saturating_add(1),
                Key::PageUp => *scroll = scroll.saturating_sub(20),
                Key::PageDown => *scroll = scroll.saturating_add(20),
                _ => {}
            },
            Screen::Verification { chat, code } => match key {
                Key::Escape => {
                    self.screen = Screen::Conversation(chat.clone());
                }
                Key::Enter | Key::Text('y') if !self.action_pending => {
                    if !verification_visible(code, self.width, self.rows) {
                        self.note =
                            "Enlarge terminal to compare full code";
                        return;
                    }
                    let command =
                        Command::Verify(chat.clone(), code.clone());
                    self.action_pending = self.queue(command);
                    self.note =
                        "Confirming displayed identity snapshot...";
                }
                _ => {}
            },
        }
    }

    fn conversation_key(&mut self, id: ChatId, key: Key) {
        if matches!(key, Key::Escape) {
            self.screen = Screen::Chats;
            return;
        }
        if matches!(key, Key::Up | Key::Down | Key::PageUp | Key::PageDown)
        {
            let current =
                chat_page(self, &id, self.width, self.rows).offset;
            let step = if matches!(key, Key::PageUp | Key::PageDown) {
                self.rows.saturating_sub(11).clamp(1, 1024)
            } else {
                1
            };
            let requested = if matches!(key, Key::Up | Key::PageUp) {
                current.saturating_add(step)
            } else {
                current.saturating_sub(step)
            };
            self.history_scroll.insert(id.clone(), requested);
            let clamped =
                chat_page(self, &id, self.width, self.rows).offset;
            self.history_scroll.insert(id, clamped);
            return;
        }
        let empty =
            self.drafts.get(&id).is_none_or(|text| text.is_empty());
        if matches!(key, Key::Verify) {
            self.verification(id);
            return;
        }
        if matches!(key, Key::Enter) {
            if self.action_pending || empty {
                return;
            }
            if self.chat(&id).is_some_and(|chat| {
                chat.verification == Verification::KeyChanged
            }) {
                self.note = "Identity changed; sending is blocked";
                return;
            }
            if self
                .chat(&id)
                .is_some_and(|chat| chat.setup != Setup::Ready)
            {
                self.note = "Setup pending; draft kept";
                return;
            }
            if !self.flush_draft(&id) {
                self.note = "Worker busy; retry shortly";
                return;
            }
            if let Some(text) = self.drafts.get(&id) {
                let command =
                    Command::Send(id, Zeroizing::new(text.to_string()));
                self.action_pending = self.queue(command);
                self.note = "Encrypting message...";
            }
            return;
        }
        let draft = self
            .drafts
            .entry(id.clone())
            .or_insert_with(|| Zeroizing::new(String::new()));
        match key {
            Key::Text(character)
                if draft.len() + character.len_utf8()
                    <= im_wire::MAX_TEXT =>
            {
                draft.push(character)
            }
            Key::Backspace => erase_last(draft),
            _ => return,
        }
        self.pending_drafts.insert(id, Zeroizing::new(draft.to_string()));
    }
}

fn draw(row: i32, text: &str, width: usize) {
    if row < 0 || width == 0 {
        return;
    }
    let safe = clean_text(text);
    let line =
        wrap_text(&safe, width).into_iter().next().unwrap_or_default();
    let _ = mvaddstr(row, 0, &line);
}

fn verification_name(value: Verification) -> &'static str {
    match value {
        Verification::Unverified => "unverified",
        Verification::Verified => "verified",
        Verification::KeyChanged => "KEY CHANGED - BLOCKED",
    }
}

fn setup_name(value: Setup) -> &'static str {
    match value {
        Setup::Pending => "pending",
        Setup::Ready => "ready",
        Setup::Expired => "expired",
    }
}

fn render(app: &mut App) {
    let mut rows = 0;
    let mut columns = 0;
    getmaxyx(stdscr(), &mut rows, &mut columns);
    erase();
    let width = columns.saturating_sub(1) as usize;
    app.width = width;
    app.rows = rows.max(0) as usize;
    if rows < 10 || width < 12 {
        draw(0, "Resize terminal", width);
        refresh();
        return;
    }
    draw(0, "im | First chat", width);
    if let Some(wizard) = &app.wizard {
        draw(2, wizard.title(), width);
        draw(4, wizard.label(), width);
        let input = if wizard.masked() {
            "*".repeat(wizard.input.chars().count().min(width))
        } else {
            clean_text(wizard.input.as_str())
        };
        let input = wrap_text(&input, width);
        draw(5, input.last().map_or("", String::as_str), width);
        draw(rows - 2, app.note, width);
        draw(rows - 1, "Enter: continue | Ctrl-C: quit", width);
        refresh();
        return;
    }
    let connection = match app.online {
        Some(true) => "Connection: online",
        Some(false) => "Connection: offline; retrying",
        None => "Connection: checking",
    };
    draw(1, connection, width);
    match &app.screen {
        Screen::Chats => render_chats(app, rows, width),
        Screen::Conversation(id) => render_chat(app, id, rows, width),
        Screen::Import(text) => {
            draw(3, "Import invitation", width);
            draw(4, "Invitation:", width);
            let lines = wrap_text(text.as_str(), width);
            let count = rows.saturating_sub(9) as usize;
            let start = lines.len().saturating_sub(count);
            for (index, line) in
                lines.iter().skip(start).take(count).enumerate()
            {
                draw(5 + index as i32, line, width);
            }
            draw(rows - 1, "Enter: import | Esc: chats", width);
        }
        Screen::Invitation { text, scroll } => {
            let lines = wrap_text(text.as_str(), width);
            let count = rows.saturating_sub(8) as usize;
            let start = (*scroll).min(lines.len().saturating_sub(count));
            draw(3, "Invitation - copy the exact wrapped text", width);
            draw(
                4,
                &format!(
                    "Lines {}-{} of {}",
                    start + 1,
                    (start + count).min(lines.len()),
                    lines.len()
                ),
                width,
            );
            for (index, line) in
                lines.iter().skip(start).take(count).enumerate()
            {
                draw(5 + index as i32, line, width);
            }
            draw(
                rows - 1,
                "Up/Down/PgUp/PgDn: scroll | Esc: chats",
                width,
            );
        }
        Screen::Verification { chat, code } => {
            draw(3, "Identity verification", width);
            if let Some(chat) = app.chat(chat) {
                draw(
                    4,
                    &format!(
                        "Verification: {}",
                        verification_name(chat.verification)
                    ),
                    width,
                );
            }
            draw(6, "Compare the full code with your peer:", width);
            for (index, line) in wrap_text(code, width)
                .iter()
                .take(rows.saturating_sub(12) as usize)
                .enumerate()
            {
                draw(8 + index as i32, line, width);
            }
            let footer = if verification_visible(code, width, app.rows) {
                "Enter or y: confirm displayed code | Esc: cancel"
            } else {
                "Enlarge terminal to compare full code | Esc: cancel"
            };
            draw(rows - 1, footer, width);
        }
    }
    let note = if app.closing {
        "Closing encrypted profile..."
    } else if app.snapshot.is_none() {
        "Opening encrypted profile..."
    } else {
        app.note
    };
    draw(rows - 2, note, width);
    refresh();
}

fn render_chats(app: &App, rows: i32, width: usize) {
    draw(3, "Chats", width);
    if let Some(snapshot) = &app.snapshot {
        if snapshot.chats.is_empty() {
            draw(5, "No chats. Create or import an invitation.", width);
        }
        let count = rows.saturating_sub(8) as usize;
        let start = app.selected.saturating_sub(count.saturating_sub(1));
        for (index, chat) in
            snapshot.chats.iter().enumerate().skip(start).take(count)
        {
            let marker = if index == app.selected { ">" } else { " " };
            draw(
                5 + (index - start) as i32,
                &format!(
                    "{} {} | Setup: {} | Verification: {}",
                    marker,
                    clean_text(&chat.label),
                    setup_name(chat.setup),
                    verification_name(chat.verification),
                ),
                width,
            );
        }
    }
    draw(
        rows - 1,
        "n: import | i: invite | v: verify | Enter: chat | q: quit",
        width,
    );
}

fn render_chat(app: &App, id: &str, rows: i32, width: usize) {
    let Some(chat) = app.chat(id) else {
        draw(3, "Chat unavailable", width);
        return;
    };
    draw(3, &format!("Chat: {}", clean_text(&chat.label)), width);
    draw(
        4,
        &format!(
            "Setup: {} | Verification: {}",
            setup_name(chat.setup),
            verification_name(chat.verification)
        ),
        width,
    );
    let problem = chat.problem.map_or("none", |value| value.description());
    draw(5, &format!("Delivery problem: {}", problem), width);
    let page = chat_page(app, id, width, rows.max(0) as usize);
    for (index, line) in page.lines.iter().enumerate() {
        draw(6 + index as i32, line, width);
    }
    let draft = app.drafts.get(id).map_or("", |draft| draft.as_str());
    draw(
        rows - 4,
        &format!("Message: {}/{} bytes", draft.len(), im_wire::MAX_TEXT),
        width,
    );
    let draft = clean_text(draft);
    let tail = tail_text(&draft, width);
    draw(rows - 3, tail, width);
    let history = if page.offset == 0 {
        "latest"
    } else if page.has_older {
        "older"
    } else {
        "oldest"
    };
    draw(
        2,
        &format!(
            "History: {} | {} lines from latest",
            history, page.offset
        ),
        width,
    );
    draw(
        rows - 1,
        concat!(
            "Up/Down/PgUp/PgDn scroll | Enter send | ",
            "^V verify | Esc chats"
        ),
        width,
    );
}

fn chat_page(
    app: &App,
    id: &str,
    width: usize,
    rows: usize,
) -> HistoryPage {
    let Some(chat) = app.chat(id) else {
        return HistoryPage { lines: vec![], offset: 0, has_older: false };
    };
    let messages = chat.messages.iter().map(|message| HistoryMessage {
        outgoing: message.outgoing,
        delivery: message.delivery,
        text: &message.text,
    });
    let offset = app.history_scroll.get(id).copied().unwrap_or(0);
    history_page(messages, width, rows.saturating_sub(11), offset)
}

pub fn run(profile: PathBuf) -> Result<()> {
    let _terminal = Terminal::start();
    let mut app = App::new(profile)?;
    while !app.stopped {
        app.events();
        app.flush_drafts();
        if app.closing && !app.quit_sent && app.pending_drafts.is_empty() {
            app.quit_sent = app.queue(Command::Quit);
        }
        render(&mut app);
        for index in 0..256 {
            timeout(if index == 0 { 40 } else { 0 });
            let Some(key) = read_key() else {
                break;
            };
            app.key(key);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_core::client::{ChatView, Delivery, MessageView};
    use std::sync::mpsc;

    fn app() -> (App, Receiver<Command>) {
        let (commands, receiver) = mpsc::sync_channel(4);
        let (_, events) = mpsc::sync_channel(8);
        let chat = ChatView {
            id: "chat".into(),
            label: "Peer".into(),
            setup: Setup::Ready,
            verification: Verification::Unverified,
            verification_code: "old displayed identity".into(),
            messages: vec![],
            draft: String::new(),
            problem: None,
            unread: 0,
            first_unread: None,
        };
        let mut app = App {
            profile: PathBuf::from("unused"),
            commands,
            events,
            wizard: None,
            snapshot: None,
            screen: Screen::Conversation("chat".into()),
            selected: 0,
            online: Some(true),
            note: "",
            drafts: BTreeMap::new(),
            pending_drafts: BTreeMap::new(),
            history_scroll: BTreeMap::new(),
            action_pending: false,
            closing: false,
            quit_sent: false,
            stopped: false,
            width: 160,
            rows: 50,
        };
        app.adopt(Snapshot {
            own_label: String::new(),
            server: String::new(),
            chats: vec![chat],
        });
        (app, receiver)
    }

    #[test]
    fn ordinary_conversation_text_can_start_with_v() {
        let (mut app, _) = app();
        app.key(Key::Text('v'));
        assert!(matches!(app.screen, Screen::Conversation(_)));
        assert_eq!(app.drafts["chat"].as_str(), "v");
    }

    #[test]
    fn typing_coalesces_the_latest_unicode_draft() {
        let (mut app, receiver) = app();
        for character in "Привет".chars() {
            app.key(Key::Text(character));
        }
        assert_eq!(app.pending_drafts.len(), 1);
        app.flush_drafts();
        let Command::Draft(chat, text) = receiver.try_recv().unwrap()
        else {
            panic!("draft command expected");
        };
        assert_eq!(chat, "chat");
        assert_eq!(text.as_str(), "Привет");
    }

    #[test]
    fn confirmation_uses_the_code_that_was_displayed() {
        let (mut app, receiver) = app();
        app.verification("chat".into());
        assert!(receiver.try_recv().is_err());
        app.snapshot.as_mut().unwrap().chats[0].verification_code =
            "new current identity".into();
        app.key(Key::Enter);
        let Command::Verify(chat, code) = receiver.try_recv().unwrap()
        else {
            panic!("verification command expected");
        };
        assert_eq!(chat, "chat");
        assert_eq!(code, "old displayed identity");
    }

    #[test]
    fn changed_identity_blocks_send_and_keeps_draft() {
        let (mut app, receiver) = app();
        app.snapshot.as_mut().unwrap().chats[0].verification =
            Verification::KeyChanged;
        app.key(Key::Text('a'));
        app.key(Key::Enter);
        assert!(receiver.try_recv().is_err());
        assert_eq!(app.drafts["chat"].as_str(), "a");
    }

    #[test]
    fn send_persists_draft_before_send_can_clear_it() {
        let (mut app, receiver) = app();
        app.key(Key::Text('a'));
        app.key(Key::Enter);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Command::Draft(_, _)
        ));
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Command::Send(_, _)
        ));
        assert!(app.pending_drafts.is_empty());
    }

    #[test]
    fn history_keys_scroll_without_changing_the_unicode_draft() {
        let (mut app, receiver) = app();
        app.snapshot.as_mut().unwrap().chats[0].messages = (0..100)
            .map(|index| MessageView {
                id: format!("message-{index}"),
                outgoing: false,
                text: format!("message {index}"),
                timestamp: 0,
                delivery: Delivery::PeerReceived,
            })
            .collect();
        app.key(Key::Text('界'));
        app.key(Key::PageUp);
        assert_eq!(app.history_scroll.get("chat"), Some(&39));
        app.key(Key::Up);
        assert_eq!(app.history_scroll.get("chat"), Some(&40));
        app.key(Key::PageDown);
        app.key(Key::Down);
        assert_eq!(app.history_scroll.get("chat"), Some(&0));
        assert_eq!(app.drafts["chat"].as_str(), "界");
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn new_messages_do_not_move_a_scrolled_history_view() {
        let (mut app, _) = app();
        let messages =
            &mut app.snapshot.as_mut().unwrap().chats[0].messages;
        *messages = (0..100)
            .map(|index| MessageView {
                id: format!("message-{index}"),
                outgoing: false,
                text: format!("message {index}"),
                timestamp: 0,
                delivery: Delivery::PeerReceived,
            })
            .collect();
        app.history_scroll.insert("chat".into(), 10);
        let before = chat_page(&app, "chat", 160, 50).lines;
        let mut snapshot = app.snapshot.clone().unwrap();
        snapshot.chats[0].messages.push(MessageView {
            id: "new".into(),
            outgoing: false,
            text: "new message ".repeat(100),
            timestamp: 0,
            delivery: Delivery::PeerReceived,
        });
        app.adopt(snapshot);
        assert!(chat_page(&app, "chat", 160, 50).lines == before);
    }
}
