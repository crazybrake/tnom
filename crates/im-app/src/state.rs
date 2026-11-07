use crate::action::Action;
use crate::commands::{self, help_lines, Place};
pub use crate::search::{find, Hit};
use crate::text::clean_text;
use crate::worker::{Command, Event, UnlockFailure};
use im_core::client::{
    ChatId, ChatView, InviteOptions, Setup, Snapshot, Verification,
};
use im_core::group::{GroupKind, InviteKind, MemberId, Rights, Role};
use im_wire::MAX_TEXT;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use zeroize::Zeroizing;

/// A member of the active group: by a typed name or by its ID.
enum Who {
    Name(String),
    Id(MemberId),
}

const SELECT_FIRST: &str = "Open a chat first";
const MAX_DEBUG_ERRORS: usize = 8;
const BUSY_TEXT: &str =
    "The profile is open in another im client; close it first";

pub enum Phase {
    Locked { first: bool },
    NeedsSetup,
    Open,
    Stopped,
}

pub enum Panel {
    None,
    Help(Vec<String>),
    Chats {
        filter: String,
    },
    Invitation(Zeroizing<String>),
    /// `member` names the group member to compare with.
    Verify {
        chat: ChatId,
        code: String,
        member: Option<MemberId>,
    },
    Status,
    Debug,
    Members,
    Requests,
    Invites,
    /// A hidden input for a new enrollment secret.
    Enroll,
}

const NOT_ALLOWED: &str = "You do not have this right";
const NOT_GROUP: &str = "Open a group first";

pub struct Notice {
    pub text: String,
    pub error: bool,
}

pub struct Matches {
    pub query: String,
    pub hits: Vec<Hit>,
    pub current: usize,
}

#[derive(Clone, Default)]
pub struct DebugStats {
    pub queue: usize,
    pub last_sync_ms: Option<u64>,
    pub errors: VecDeque<&'static str>,
}

pub enum Unread {
    None,
    One { label: String, count: usize },
    Many { count: usize },
}

pub struct AppState {
    pub phase: Phase,
    pub panel: Panel,
    pub snapshot: Snapshot,
    pub active: Option<ChatId>,
    pub online: Option<bool>,
    pub path: PathBuf,
    pub notice: Option<Notice>,
    pub search: Option<Matches>,
    pub debug: Option<DebugStats>,
    pub at_bottom: bool,
    pub new_marker: Option<usize>,
    pub startup_failures: u32,
    pub unlock_failure: Option<UnlockFailure>,
    known_chats: Option<BTreeSet<ChatId>>,
    new_chats: BTreeSet<ChatId>,
    drafts: BTreeMap<ChatId, Zeroizing<String>>,
    stored: BTreeMap<ChatId, Zeroizing<String>>,
    pending_drafts: BTreeMap<ChatId, Zeroizing<String>>,
    composer_update: Option<Zeroizing<String>>,
    action_pending: bool,
    read_pending: bool,
    generation: u64,
}

// Text typed as a command can hold a secret, so it stays in memory.
fn is_command_text(text: &str) -> bool {
    commands::is_secret_text(text)
        || (text.starts_with('/')
            && !text.starts_with("//")
            && !text.contains('\n'))
}

impl AppState {
    pub fn new(first: bool, path: PathBuf, debug: bool) -> Self {
        Self {
            phase: Phase::Locked { first },
            panel: Panel::None,
            snapshot: Snapshot {
                chats: Vec::new(),
                own_label: String::new(),
                server: String::new(),
            },
            active: None,
            online: None,
            path,
            notice: None,
            search: None,
            debug: debug.then(DebugStats::default),
            at_bottom: true,
            new_marker: None,
            startup_failures: 0,
            unlock_failure: None,
            known_chats: None,
            new_chats: BTreeSet::new(),
            drafts: BTreeMap::new(),
            stored: BTreeMap::new(),
            pending_drafts: BTreeMap::new(),
            composer_update: None,
            action_pending: false,
            read_pending: false,
            generation: 0,
        }
    }

    pub fn active_chat(&self) -> Option<&ChatView> {
        let id = self.active.as_ref()?;
        self.snapshot.chats.iter().find(|chat| &chat.id == id)
    }

    /// Where the user types now, for command suggestions.
    pub fn place(&self) -> Place {
        let chat = self.active_chat();
        Place {
            chat: chat.is_some(),
            group: chat.is_some_and(|chat| chat.kind == GroupKind::Group),
            rights: chat.map_or(Rights(0), |chat| chat.rights),
            debug: self.debug.is_some(),
        }
    }

    // The active group, or a notice.
    fn active_group(&mut self) -> Option<ChatView> {
        match self.active_chat() {
            Some(chat) if chat.kind == GroupKind::Group => {
                Some(chat.clone())
            }
            _ => {
                self.fail(NOT_GROUP);
                None
            }
        }
    }

    // A member by local name: an exact name, or a unique prefix.
    fn member(&mut self, chat: &ChatView, name: &str) -> Option<MemberId> {
        let lower = name.to_lowercase();
        // An alias or a local name selects; an own name never does,
        // because anyone can choose any own name.
        let names = |m: &&im_core::client::MemberView| {
            let mut names = vec![m.name.to_lowercase()];
            names.extend(m.alias.as_ref().map(|a| a.to_lowercase()));
            names
        };
        let exact: Vec<_> = chat
            .members
            .iter()
            .filter(|m| names(m).contains(&lower))
            .collect();
        let prefix: Vec<_> = chat
            .members
            .iter()
            .filter(|m| names(m).iter().any(|n| n.starts_with(&lower)))
            .collect();
        match (exact.as_slice(), prefix.as_slice()) {
            ([one], _) | ([], [one]) => Some(one.id.clone()),
            ([], []) => {
                self.fail("No member has this name");
                None
            }
            _ => {
                self.fail("More than one member has this name");
                None
            }
        }
    }

    // The ID of a member of this group; a name needs a unique match.
    fn resolve(&mut self, chat: &ChatView, who: Who) -> Option<MemberId> {
        match who {
            Who::Name(name) => self.member(chat, &name),
            Who::Id(id) => {
                if chat.members.iter().any(|m| m.id == id) {
                    Some(id)
                } else {
                    self.fail("No member has this name");
                    None
                }
            }
        }
    }

    fn set_role(&mut self, who: Who, role: Role) -> Vec<Command> {
        self.group_command(Rights::GRANT, |state, chat| {
            let member = state.resolve(&chat, who)?;
            Some(Command::SetRole(chat.id, member, role))
        })
    }

    fn remove_member(&mut self, who: Who) -> Vec<Command> {
        self.group_command(Rights::REMOVE, |state, chat| {
            let member = state.resolve(&chat, who)?;
            Some(Command::Remove(chat.id, member))
        })
    }

    fn alias_member(
        &mut self,
        who: Who,
        alias: Option<String>,
    ) -> Vec<Command> {
        self.group_command(0, |state, chat| {
            let member = state.resolve(&chat, who)?;
            Some(Command::Alias(chat.id, member, alias))
        })
    }

    fn show_member_verify(&mut self, who: Who) {
        let Some(chat) = self.active_group() else {
            return;
        };
        let Some(id) = self.resolve(&chat, who) else {
            return;
        };
        let found = chat.members.iter().find(|m| m.id == id);
        if let Some(found) = found.filter(|m| !m.own) {
            self.panel = Panel::Verify {
                chat: chat.id.clone(),
                code: found.code.clone(),
                member: Some(id),
            };
        } else {
            self.fail("Choose another member");
        }
    }

    // A group command for the active group, after a check of the right
    // that it needs. The service checks again; this only saves a trip.
    fn group_command(
        &mut self,
        right: u8,
        make: impl FnOnce(&mut Self, ChatView) -> Option<Command>,
    ) -> Vec<Command> {
        let Some(chat) = self.active_group() else {
            return Vec::new();
        };
        if !chat.rights.has(right) {
            self.fail(NOT_ALLOWED);
            return Vec::new();
        }
        match make(self, chat) {
            Some(command) => {
                self.action_pending = true;
                vec![command]
            }
            None => Vec::new(),
        }
    }

    /// Rises at each new snapshot. A view rebuilds its rows only when
    /// this value changes, not at each event.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn draft(&self, id: &str) -> &str {
        self.drafts.get(id).map_or("", |text| text.as_str())
    }

    /// New composer text after a chat change or a completed send.
    pub fn take_composer_update(&mut self) -> Option<Zeroizing<String>> {
        self.composer_update.take()
    }

    /// The next draft write, with coalesced text.
    pub fn take_draft_command(&mut self) -> Option<Command> {
        let id = self.pending_drafts.keys().next()?.clone();
        let text = self.pending_drafts.remove(&id)?;
        self.stored.insert(id.clone(), text.clone());
        Some(Command::Draft(id, text))
    }

    /// True for a chat that appeared in this run and is not opened yet.
    pub fn is_new(&self, id: &str) -> bool {
        self.new_chats.contains(id)
    }

    // Notes each chat that becomes ready after the first snapshot. A chat
    // from an own contact code appears early, so readiness is the event.
    fn note_new_chats(&mut self, snapshot: &Snapshot) {
        let ready = snapshot
            .chats
            .iter()
            .filter(|chat| chat.setup == Setup::Ready);
        let Some(known) = self.known_chats.as_mut() else {
            self.known_chats =
                Some(ready.map(|chat| chat.id.clone()).collect());
            return;
        };
        let mut arrived = None;
        for chat in ready {
            if known.insert(chat.id.clone()) {
                self.new_chats.insert(chat.id.clone());
                arrived = Some(clean_text(&chat.label));
            }
        }
        if let Some(label) = arrived {
            self.say(format!("New chat with {label}; Ctrl-O opens chats"));
        }
    }

    pub fn other_unread(&self) -> Unread {
        let mut others = self
            .snapshot
            .chats
            .iter()
            .filter(|chat| Some(&chat.id) != self.active.as_ref())
            .filter(|chat| chat.unread > 0 || self.is_new(&chat.id));
        let Some(first) = others.next() else {
            return Unread::None;
        };
        let rest: Vec<&ChatView> = others.collect();
        if rest.is_empty() {
            return Unread::One {
                label: first.label.clone(),
                count: first.unread,
            };
        }
        let count = rest
            .iter()
            .chain(std::iter::once(&first))
            .map(|chat| chat.unread.max(1))
            .sum::<usize>();
        Unread::Many { count }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice { text: text.into(), error: false });
    }

    fn fail(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice { text: text.into(), error: true });
    }

    fn select(&mut self, id: ChatId) {
        self.composer_update =
            Some(Zeroizing::new(self.draft(&id).to_owned()));
        self.new_chats.remove(&id);
        self.active = Some(id);
        self.search = None;
        self.read_pending = false;
        self.at_bottom = true;
        self.new_marker =
            self.active_chat().and_then(|chat| chat.first_unread);
    }

    fn adopt(&mut self, snapshot: Snapshot) {
        self.generation = self.generation.wrapping_add(1);
        self.note_new_chats(&snapshot);
        for chat in &snapshot.chats {
            self.drafts
                .entry(chat.id.clone())
                .or_insert_with(|| Zeroizing::new(chat.draft.clone()));
            self.stored
                .entry(chat.id.clone())
                .or_insert_with(|| Zeroizing::new(chat.draft.clone()));
        }
        self.snapshot = snapshot;
        if self.active_chat().is_none() {
            match self.snapshot.chats.first().map(|c| c.id.clone()) {
                Some(id) => self.select(id),
                None => self.active = None,
            }
        }
        if self.new_marker.is_none() {
            self.new_marker =
                self.active_chat().and_then(|chat| chat.first_unread);
        }
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::NeedsSetup => {
                self.phase = Phase::NeedsSetup;
                self.say("Complete the service setup");
            }
            Event::Ready(snapshot) => {
                self.phase = Phase::Open;
                self.adopt(snapshot);
                self.say("Profile unlocked");
            }
            Event::Update(snapshot, online) => {
                self.adopt(snapshot);
                self.online = Some(online);
            }
            Event::Invitation(text, snapshot) => {
                self.adopt(snapshot);
                self.panel = Panel::Invitation(text);
                self.action_pending = false;
            }
            Event::Imported(chat, snapshot) => {
                self.adopt(snapshot);
                self.select(chat);
                self.action_pending = false;
                self.say("Invitation accepted; setup pending");
            }
            Event::Sent(chat, text, snapshot) => {
                let matches = self.draft(&chat) == text.as_str();
                if matches {
                    let empty = Zeroizing::new(String::new());
                    self.drafts.insert(chat.clone(), empty.clone());
                    self.stored.insert(chat.clone(), empty.clone());
                    if self.active.as_ref() == Some(&chat) {
                        self.composer_update = Some(empty);
                    }
                }
                self.adopt(snapshot);
                self.action_pending = false;
                self.at_bottom = true;
                self.new_marker = None;
            }
            Event::Verified(snapshot) => {
                self.adopt(snapshot);
                self.panel = Panel::None;
                self.action_pending = false;
                self.say("Displayed identity code verified locally");
            }
            Event::Changed(text, snapshot) => {
                self.adopt(snapshot);
                self.action_pending = false;
                self.say(text);
            }
            Event::Named(links, snapshot) => {
                self.adopt(snapshot);
                self.action_pending = false;
                if links.is_empty() {
                    self.say("Name change sent");
                } else {
                    let clean: Vec<String> = links
                        .iter()
                        .map(|l| crate::text::clean_text(l))
                        .collect();
                    self.fail(format!(
                        "Name change sent; it also links you in: {}",
                        clean.join(", ")
                    ));
                }
            }
            Event::Created(chat, snapshot) => {
                self.adopt(snapshot);
                self.select(chat);
                self.action_pending = false;
                self.say("Group created; /invite or /link adds people");
            }
            Event::Renamed(snapshot) => {
                self.adopt(snapshot);
                self.action_pending = false;
            }
            Event::Read(snapshot) => {
                self.adopt(snapshot);
                self.read_pending = false;
            }
            Event::Synced(spent) => {
                if let Some(debug) = self.debug.as_mut() {
                    debug.last_sync_ms = Some(spent);
                }
            }
            Event::Problem(message) => {
                if let Some(debug) = self.debug.as_mut() {
                    if debug.errors.len() == MAX_DEBUG_ERRORS {
                        debug.errors.pop_front();
                    }
                    debug.errors.push_back(message);
                }
                self.read_pending = false;
                self.fail(message);
            }
            Event::Failed(startup, message) => {
                if let Some(debug) = self.debug.as_mut() {
                    if debug.errors.len() == MAX_DEBUG_ERRORS {
                        debug.errors.pop_front();
                    }
                    debug.errors.push_back(message);
                }
                if startup {
                    self.startup_failures += 1;
                    self.phase =
                        Phase::Locked { first: !self.path.exists() };
                }
                self.action_pending = false;
                self.read_pending = false;
                self.fail(message);
            }
            Event::UnlockFailed(failure) => {
                let message = match failure {
                    UnlockFailure::Busy => BUSY_TEXT,
                    UnlockFailure::Password | UnlockFailure::Other => {
                        "Unlock or setup failed"
                    }
                };
                self.unlock_failure = Some(failure);
                self.apply(Event::Failed(true, message));
            }
            Event::Stopped => self.phase = Phase::Stopped,
        }
    }

    fn edit_draft(&mut self, text: Zeroizing<String>) {
        let Some(id) = self.active.clone() else {
            return;
        };
        let target = if is_command_text(&text) {
            Some(Zeroizing::new(String::new()))
        } else if text.len() <= MAX_TEXT {
            Some(text.clone())
        } else {
            None
        };
        self.drafts.insert(id.clone(), text);
        let Some(target) = target else {
            return;
        };
        let same = self
            .stored
            .get(&id)
            .is_some_and(|stored| stored.as_str() == target.as_str());
        if same {
            self.pending_drafts.remove(&id);
        } else {
            self.pending_drafts.insert(id, target);
        }
    }

    fn send(&mut self, text: Zeroizing<String>) -> Vec<Command> {
        let Some(chat) = self.active_chat() else {
            self.fail(SELECT_FIRST);
            return Vec::new();
        };
        let id = chat.id.clone();
        let verification = chat.verification;
        let setup = chat.setup;
        let refused = chat.kind == GroupKind::Group
            && !chat.rights.has(Rights::SEND);
        self.drafts.insert(id.clone(), text.clone());
        if verification == Verification::KeyChanged {
            self.fail("Identity changed; sending is blocked");
            return Vec::new();
        }
        if setup != Setup::Ready {
            self.fail("Setup pending; draft kept");
            return Vec::new();
        }
        if refused {
            self.fail(NOT_ALLOWED);
            return Vec::new();
        }
        if text.len() > MAX_TEXT {
            self.fail(format!("Message is above {MAX_TEXT} bytes"));
            return Vec::new();
        }
        if self.action_pending {
            return Vec::new();
        }
        self.action_pending = true;
        self.pending_drafts.remove(&id);
        self.stored.insert(id.clone(), text.clone());
        vec![
            Command::Draft(id.clone(), text.clone()),
            Command::Send(id, text),
        ]
    }

    fn open_name(&mut self, name: &str) {
        let chats = &self.snapshot.chats;
        let exact: Vec<&ChatView> =
            chats.iter().filter(|chat| chat.label == name).collect();
        let lower = name.to_lowercase();
        let prefix: Vec<&ChatView> = chats
            .iter()
            .filter(|chat| chat.label.to_lowercase().starts_with(&lower))
            .collect();
        let found = match (exact.as_slice(), prefix.as_slice()) {
            ([one], _) => Ok(one.id.clone()),
            ([], [one]) => Ok(one.id.clone()),
            ([], []) => Err("No chat has this name"),
            _ => Err("More than one chat has this name"),
        };
        match found {
            Ok(id) => self.select(id),
            Err(text) => self.fail(text),
        }
    }

    fn help(&mut self, name: Option<String>) {
        let Some(name) = name else {
            self.panel =
                Panel::Help(commands::help_lines_for(self.place()));
            return;
        };
        let name = name.trim_start_matches('/');
        let line = commands::REGISTRY
            .iter()
            .position(|spec| spec.name == name)
            .map(|index| help_lines().swap_remove(index));
        match line {
            Some(line) => self.panel = Panel::Help(vec![line]),
            None => self.fail("Unknown command"),
        }
    }

    fn move_search(&mut self, forward: bool) {
        let Some(search) = self.search.as_mut() else {
            return;
        };
        let count = search.hits.len();
        if count > 0 {
            let step = if forward { 1 } else { count - 1 };
            search.current = (search.current + step) % count;
        }
    }

    /// Changes state and returns the worker commands, with no input or
    /// output, so that a test can check each transition.
    pub fn dispatch(&mut self, action: Action) -> Vec<Command> {
        match action {
            Action::Help(name) => self.help(name),
            Action::ShowChats => {
                self.panel = Panel::Chats { filter: String::new() };
            }
            Action::Open(name) => {
                self.open_name(&name);
                self.panel = Panel::None;
            }
            Action::SelectChat(id) => {
                if self.snapshot.chats.iter().any(|chat| chat.id == id) {
                    self.select(id);
                }
                self.panel = Panel::None;
            }
            Action::Contact => {
                self.action_pending = true;
                return vec![Command::CreateContact];
            }
            Action::Join(code) => {
                self.action_pending = true;
                return vec![Command::Import(code)];
            }
            Action::ShowVerify(None) => match self.active_chat() {
                Some(chat) => {
                    self.panel = Panel::Verify {
                        chat: chat.id.clone(),
                        code: chat.verification_code.clone(),
                        member: None,
                    };
                }
                None => self.fail(SELECT_FIRST),
            },
            Action::ShowVerify(Some(name)) => {
                self.show_member_verify(Who::Name(name));
            }
            Action::ShowVerifyMember(id) => {
                self.show_member_verify(Who::Id(id));
            }
            Action::ConfirmVerify => {
                if let Panel::Verify { chat, code, member } = &self.panel {
                    self.action_pending = true;
                    return vec![match member {
                        Some(member) => Command::VerifyMember(
                            chat.clone(),
                            member.clone(),
                            code.clone(),
                        ),
                        None => {
                            Command::Verify(chat.clone(), code.clone())
                        }
                    }];
                }
            }
            Action::CreateGroup(name) => {
                self.action_pending = true;
                return vec![Command::CreateGroup(name)];
            }
            Action::Invite => {
                return self.group_command(Rights::INVITE, |_, chat| {
                    Some(Command::CreateInvite(
                        chat.id,
                        InviteOptions {
                            kind: InviteKind::Once,
                            uses: 1,
                            days: 1,
                            approval: false,
                        },
                    ))
                });
            }
            Action::Link { uses, days, approval } => {
                return self.group_command(Rights::INVITE, |_, chat| {
                    Some(Command::CreateInvite(
                        chat.id,
                        InviteOptions {
                            kind: InviteKind::Link,
                            uses,
                            days,
                            approval,
                        },
                    ))
                });
            }
            Action::ShowInvites => {
                if self.active_group().is_some() {
                    self.panel = Panel::Invites;
                }
            }
            Action::ShowRequests => {
                if self.active_group().is_some() {
                    self.panel = Panel::Requests;
                }
            }
            Action::ShowMembers => {
                if self.active_group().is_some() {
                    self.panel = Panel::Members;
                }
            }
            Action::Revoke(number) => {
                return self.group_command(Rights::INVITE, |_, chat| {
                    Some(Command::Revoke(chat.id, number))
                });
            }
            Action::Approve(number) => {
                return self.group_command(Rights::INVITE, |_, chat| {
                    Some(Command::Approve(chat.id, number))
                });
            }
            Action::Reject(number) => {
                return self.group_command(Rights::INVITE, |_, chat| {
                    Some(Command::Reject(chat.id, number))
                });
            }
            Action::SetRole(name, role) => {
                return self.set_role(Who::Name(name), role);
            }
            Action::SetRoleOf(id, role) => {
                return self.set_role(Who::Id(id), role);
            }
            Action::Rights(changes) => {
                return self.group_command(Rights::GRANT, |_, chat| {
                    let mut rights = chat.admin_rights.0;
                    for (add, right) in changes {
                        if add {
                            rights |= right;
                        } else {
                            rights &= !right;
                        }
                    }
                    Some(Command::SetAdminRights(chat.id, Rights(rights)))
                });
            }
            Action::Remove(name) => {
                return self.remove_member(Who::Name(name));
            }
            Action::RemoveMember(id) => {
                return self.remove_member(Who::Id(id));
            }
            Action::SetName(name) => {
                return self.group_command(0, |_, chat| {
                    Some(Command::SetName(chat.id, name))
                });
            }
            Action::Alias(name, alias) => {
                return self.alias_member(Who::Name(name), alias);
            }
            Action::AliasOf(id, alias) => {
                return self.alias_member(Who::Id(id), alias);
            }
            Action::Title(title) => {
                return self.group_command(Rights::EDIT, |_, chat| {
                    Some(Command::Title(chat.id, title))
                });
            }
            Action::DeleteMessage(id) => {
                let Some(chat) = self.active_chat() else {
                    return Vec::new();
                };
                let allowed = chat
                    .messages
                    .iter()
                    .any(|message| message.id == id && message.can_delete);
                let chat = chat.id.clone();
                if !allowed {
                    self.fail(NOT_ALLOWED);
                    return Vec::new();
                }
                self.action_pending = true;
                return vec![Command::DeleteMessage(chat, id)];
            }
            Action::ShowEnroll => self.panel = Panel::Enroll,
            Action::EnrollCode(code) => {
                if code.connection.endpoint != self.snapshot.server {
                    self.fail("This server code is for another server");
                    return Vec::new();
                }
                self.panel = Panel::None;
                self.action_pending = true;
                return vec![Command::Enroll(code.enrollment)];
            }
            Action::Enroll(token) => {
                self.panel = Panel::None;
                self.action_pending = true;
                return vec![Command::Enroll(token)];
            }
            Action::Leave => {
                return self.group_command(0, |_, chat| {
                    Some(Command::Leave(chat.id))
                });
            }
            Action::Rename(name) => match self.active.clone() {
                Some(id) => {
                    self.action_pending = true;
                    return vec![Command::Rename(id, name)];
                }
                None => self.fail(SELECT_FIRST),
            },
            Action::Search(query) => match self.active_chat() {
                Some(chat) => {
                    let hits = find(&chat.messages, &query);
                    if hits.is_empty() {
                        self.search = None;
                        self.fail("No matches");
                    } else {
                        let current = hits.len() - 1;
                        self.search =
                            Some(Matches { query, hits, current });
                    }
                }
                None => self.fail(SELECT_FIRST),
            },
            Action::SearchNext => self.move_search(true),
            Action::SearchPrevious => self.move_search(false),
            Action::ClosePanel => {
                if matches!(self.panel, Panel::None) {
                    self.search = None;
                }
                self.panel = Panel::None;
            }
            Action::Status => self.panel = Panel::Status,
            Action::Debug => {
                if self.debug.is_some() {
                    self.panel = Panel::Debug;
                } else {
                    self.fail("Start with --debug to use this command");
                }
            }
            Action::Quit => {
                let mut commands = Vec::new();
                while let Some(command) = self.take_draft_command() {
                    commands.push(command);
                }
                commands.push(Command::Quit);
                return commands;
            }
            Action::Send(text) => return self.send(text),
            Action::EditDraft(text) => self.edit_draft(text),
            Action::MarkRead => {
                let chat = self.active_chat();
                let unread = chat.is_some_and(|chat| chat.unread > 0);
                if self.at_bottom && unread && !self.read_pending {
                    if let Some(id) = self.active.clone() {
                        self.read_pending = true;
                        return vec![Command::MarkRead(id)];
                    }
                }
            }
            Action::Unlock { password, setup } => {
                return vec![Command::Unlock {
                    path: self.path.clone(),
                    password,
                    setup,
                }];
            }
            Action::Setup(setup) => return vec![Command::Setup(setup)],
        }
        Vec::new()
    }
}
