mod personal_invitation;

use crate::action::Action;
use crate::commands::{self, help_lines, Parsed, Place};
pub use crate::search::{find, Hit};
use crate::text::{clean_text, preview_line};
use crate::view::{CodeConfirm, JoinConfirm, ViewId, ViewState};
use crate::worker::{Command, Event, UnlockFailure};
use im_core::backup::RecoveryKey;
use im_core::client::Bridges;
use im_core::client::{
    preview_code, AccessProblem, AskView, ChatId, ChatView, CodePreview,
    Delivery, InviteOptions, JoinProblem, MessageId, MessageView, Problem,
    Setup, Snapshot, Verification,
};
use im_core::client::{Appearance, AppearanceField};
use im_core::group::{GroupKind, InviteKind, MemberId, Rights, Role};
use im_core::vault::profile_exists;
pub use im_net::TorStatus;
use im_wire::{Token, MAX_TEXT};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

type AppearanceChange = (Option<ChatId>, AppearanceField, Option<u32>);

enum GroupCreation {
    OpenIn(ViewId),
    Background(ViewId),
}

pub struct LocalSend {
    pub message: MessageView,
    pub after: Option<MessageId>,
}

/// A member of the active group: by a typed name or by its ID.
enum Who {
    Name(String),
    Id(MemberId),
}

const SELECT_FIRST: &str = "Open a chat first";
const SEND_STORED: &str =
    "The message is saved and goes out later; do not send it again";
/// A code needs both persons in the chat.
pub const VERIFY_WAITS: &str = "Verify needs the other person in the chat";
const NO_LINK_REQUEST: &str = "No device waits to link";
const MAX_DEBUG_ERRORS: usize = 8;
/// The notice on a device that another own device removed.
const REMOVED_TEXT: &str =
    "This device was removed from the profile; it no longer syncs";
/// The notice of a return: the primary brought an own device back into
/// a chat that a removal took it from.
fn returned_text(device: &str, chat: &str) -> String {
    format!(
        "{device} is back in {chat}: a removal took it from the chat by \
         mistake."
    )
}
/// The notice of a self log that refused this device in 3 passes.
const SELF_LOG_CLOSED_TEXT: &str =
    "This device cannot write to the log of your devices. Another \
     device may have taken it. Remove the devices that you do not \
     trust.";
/// The notice of a removal that another device stopped: it rotated
/// the tokens of the self log first.
fn removal_lost_text(device: &str) -> String {
    format!("The removal of {device} did not go through. Try again.")
}
const BUSY_TEXT: &str =
    "The profile is open in another client; close it first";

pub enum Phase {
    Locked {
        first: bool,
    },
    NeedsSetup,
    /// Chats of a backup in a profile with no server: only to read.
    Reading,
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
    Devices,
    /// A hidden input for the profile password of a device link.
    LinkPassword,
    /// A hidden input for the profile password of a device removal.
    RemovePassword,
    /// The words of a new recovery key, then the three asked ones.
    RecoveryKey,
    /// An input for the words of the recovery key of a lost primary.
    OldWords,
    /// The question before a new recovery key that loses so many chats.
    KeyLoss(crate::recovery::Loss),
    /// The state of the backups.
    Backup,
    /// `recovery::RETURN_GUIDE`, or one line with no keys.
    ReturnGuide,
}

/// One backup file on its way to the share sheet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum BackupFile {
    #[default]
    None,
    Writing,
    Ready(PathBuf),
    Failed(&'static str),
}

impl Panel {
    /// A form with a hidden or secret input takes the whole keyboard.
    pub fn is_form(&self) -> bool {
        matches!(
            self,
            Self::Enroll
                | Self::LinkPassword
                | Self::RemovePassword
                | Self::RecoveryKey
                | Self::OldWords
                | Self::KeyLoss(_)
        )
    }
}

const NOT_ALLOWED: &str = "You do not have this right";
/// The terminal command that answers it.
pub const DELETE_HERE_HINT: &str = "/leave here";
/// The terminal commands that add people to a new group.
pub const GROUP_HINT: &str = "/invite or /link";
/// The terminal command that enrolls again.
pub const ENROLL_HINT: &str = "/enroll";
/// The terminal command that shows the connection.
pub const STATUS_HINT: &str = "/status";
/// The terminal commands that answer an ask or an offer.
pub const ACCESS_HINT: &str = "/access accept or /access refuse";
pub const REFUSE_HINT: &str = "/access refuse";
const NEW_PROFILE_ONLY: &str = "Restore works in a new profile only";
const REMOVE_HINT: &str = "/remove again removes the member anyway";
/// The terminal command that goes from the restored chats to a server.
const SETUP_HINT: &str = "/setup";
const SETUP_FIRST: &str = "Set up a server first";
/// The answer in a chat that came from a backup.
pub const ONLY_TO_READ: &str =
    "This chat is from a backup. You can only read it";
const LEAVE_RESTORED: &str =
    "/leave again deletes these old messages from this device. The \
     backup file stays.";
const LEAVE_RETURNING: &str =
    "/leave again deletes these old messages from this device, and tnom \
     does not return to this chat. The backup file stays.";
/// The question before a restored chat goes, in a window.
pub const RESTORED_GOES: &str =
    "The old messages of this chat go from this device. The backup file \
     stays. Nobody else sees it.";
pub const RETURNING_GOES: &str =
    "The old messages of this chat go from this device, and tnom does not \
     return to it. The backup file stays. Nobody else sees it.";

/// `RESTORED_GOES` for this chat.
pub fn restored_goes(chat: &ChatView) -> &'static str {
    match chat.returning {
        Some(_) => RETURNING_GOES,
        None => RESTORED_GOES,
    }
}
const NOT_GROUP: &str = "Open a group first";

#[derive(Clone)]
pub struct Notice {
    pub text: String,
    pub error: bool,
    /// A terminal command or shortcut for the notice. Only the terminal
    /// view shows it; the GUI has a button for it.
    pub hint: Option<&'static str>,
    /// An open sheet shows this error, so the GUI shows it at no other
    /// place. The terminal has one place for each error.
    pub in_sheet: bool,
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

// The start of the ID of a text that waits for the worker.
const WAITING: &str = "waiting-";

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

struct WaitingSend {
    chat: ChatId,
    text: Zeroizing<String>,
    id: MessageId,
    timestamp: u64,
}

struct InvitationOutput {
    token: u64,
    view: ViewId,
    chat: ChatId,
    visible: bool,
    pending: bool,
}

pub struct AppState {
    pub(crate) settings_background: Option<Option<u32>>,
    pub(crate) settings_bridges_pending: Option<(ViewId, u64)>,
    pub(crate) profile_generation: u64,
    pub(crate) settings_pending: Option<(ViewId, u64)>,
    pub phase: Phase,
    pub snapshot: Snapshot,
    pub appearance: Appearance,
    pub last_group_server: Option<im_core::client::ServerKey>,
    saved_appearance: Appearance,
    pending_appearance: VecDeque<AppearanceChange>,
    pub online: Option<bool>,
    /// A real sync attempt runs on the worker.
    pub connecting: bool,
    /// Old health is unconfirmed until the foreground refresh finishes.
    pub connection_pending: bool,
    /// The state of Tor; off while no server needs it.
    pub tor: TorStatus,
    /// The Tor bridges of the profile, as the worker last told.
    pub bridges: Bridges,
    /// The backups of the profile, as the worker last told.
    pub backup: im_core::client::BackupView,
    /// The backup file that the person sends.
    pub backup_file: BackupFile,
    /// The person asked for a restore in this run: its answer opens the
    /// guide.
    restoring: bool,
    /// Why the last restore did not work, until the client takes it.
    pub restore_error: Option<&'static str>,
    /// Why the old words were not taken, for their form.
    pub roots_error: Option<String>,
    /// The worker has the old words.
    pub roots_pending: bool,
    /// The new recovery key while `Panel::RecoveryKey` is open.
    pub key_form: Option<crate::recovery::KeyForm>,
    /// The largest time of a return that a notice showed.
    returns_seen: u64,
    /// The self log notice showed while `self_log_closed` is on.
    self_log_shown: bool,
    /// The lost removal whose notice showed.
    removal_shown: Option<String>,
    pub path: PathBuf,
    pub notice: Option<Notice>,
    notice_chat: Option<ChatId>,
    pub debug: Option<DebugStats>,
    pub startup_failures: u32,
    /// Failed actions after the start, for a form that waits.
    pub action_failures: u32,
    pub unlock_failure: Option<UnlockFailure>,
    known_chats: Option<BTreeSet<ChatId>>,
    new_chats: BTreeSet<ChatId>,
    drafts: BTreeMap<ChatId, Zeroizing<String>>,
    stored: BTreeMap<ChatId, Zeroizing<String>>,
    pending_drafts: BTreeMap<ChatId, Zeroizing<String>>,
    /// The chat of the main view that the profile keeps, to write it
    /// only when it changes.
    kept_chat: Option<ChatId>,
    /// The phone can show its list while a chat is still selected.
    main_chat_visible: bool,
    /// A direct chat that a first /leave asked about.
    leave_asked: Option<ChatId>,
    /// A removal in a group with no proof that the last action asked
    /// about, and the name of the maker in the question.
    remove_asked: Option<(ChatId, MemberId, String)>,
    /// The guide of a restore opened, and no command closed it yet.
    guide_open: bool,
    /// The worker sent the state of the backups in this open session.
    backup_known: bool,
    /// The notice of `Snapshot.replaced` showed.
    replaced_shown: bool,
    leaving: BTreeSet<ChatId>,
    left_chat_views: BTreeSet<ViewId>,
    /// A chat whose leave could not reach its server: the question of a
    /// delete on this device only waits for an answer.
    pub delete_here: Option<ChatId>,
    action_pending: bool,
    invitation_output: Option<InvitationOutput>,
    personal_invitation_pending: Option<(ViewId, u64)>,
    /// The texts that wait for the worker to send them. Each shows at
    /// once at the end of its chat, also after a new snapshot, until its
    /// `Sent` or `SendFailed` comes.
    waiting_sends: Vec<WaitingSend>,
    /// The local rows, waiting and preview, whose text the vault holds
    /// already. The next snapshot shows it, so these rows go with it.
    stored_sends: Vec<MessageId>,
    waiting_next: u64,
    send_previews: BTreeMap<ChatId, Vec<LocalSend>>,
    failed_sends: BTreeMap<ChatId, Vec<LocalSend>>,
    group_creation: Option<GroupCreation>,
    /// The server of a contact code that was asked for, until its
    /// answer comes.
    contact_on: Option<String>,
    generation: u64,
    views: BTreeMap<ViewId, ViewState>,
    // the view of the running dispatch or event; MAIN outside of them.
    current: ViewId,
    // the view whose action waits for an event that opens a panel.
    sender: ViewId,
    next_view: u32,
}

/// An owner, or an admin with `invite`, decides join requests. The
/// core refuses a stale decision too.
pub fn approver(chat: &ChatView) -> bool {
    match chat.role {
        Some(Role::Owner) => true,
        Some(Role::Admin) => chat.admin_rights.has(Rights::INVITE),
        _ => false,
    }
}

// Text typed as a command can hold a secret, so it stays in memory.
fn is_command_text(text: &str) -> bool {
    commands::is_secret_text(text)
        || (text.starts_with('/')
            && !text.starts_with("//")
            && !text.contains('\n'))
}

/// The actions that work with no server, on the restored chats.
fn reads(action: &Action) -> bool {
    matches!(
        action,
        Action::Help(_)
            | Action::DismissNotice
            | Action::ShowChats
            | Action::Open(_)
            | Action::SelectChat(_)
            | Action::Unselect
            | Action::Search(_)
            | Action::SearchNext
            | Action::SearchPrevious
            | Action::ClosePanel
            | Action::Status
            | Action::Debug
            | Action::Quit
            | Action::EditDraft(_)
            | Action::MarkRead
            | Action::ShowSetup
            | Action::ShowGuide
            | Action::Leave { .. }
    )
}

/// The actions between a question about a removal and its yes: the yes
/// itself, its typing, and what a screen does by itself.
fn keeps_question(action: &Action) -> bool {
    matches!(
        action,
        Action::Remove(_)
            | Action::RemoveMember(_)
            | Action::EditDraft(_)
            | Action::DismissNotice
            | Action::MarkRead
            | Action::LoadAppearance
    )
}

/// A name as one word of a command: a space becomes a "-".
pub(crate) fn one_word(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join("-")
}

/// A member by local name: an exact name, or a unique prefix. A "-" can
/// stand for a space.
pub(crate) fn find_member(
    chat: &ChatView,
    name: &str,
) -> Result<MemberId, &'static str> {
    let lower = name.to_lowercase();
    // An alias or a local name selects; an own name never does,
    // because anyone can choose any own name.
    let names = |m: &&im_core::client::MemberView| {
        let mut names = vec![m.name.to_lowercase()];
        names.extend(m.alias.as_ref().map(|a| a.to_lowercase()));
        let words: Vec<_> = names.iter().map(|n| one_word(n)).collect();
        names.extend(words);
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
        ([one], _) | ([], [one]) => Ok(one.id.clone()),
        ([], []) => Err("No member has this name"),
        _ => Err("More than one member has this name"),
    }
}

impl AppState {
    pub fn new(first: bool, path: PathBuf, debug: bool) -> Self {
        Self {
            profile_generation: 0,
            settings_pending: None,
            settings_background: None,
            settings_bridges_pending: None,
            phase: Phase::Locked { first },
            snapshot: Snapshot {
                chats: Vec::new(),
                own_label: String::new(),
                server: String::new(),
                gateways: Vec::new(),
                last_chat: None,
                code_warning: true,
                devices: Vec::new(),
                has_self: false,
                has_access: false,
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
            },
            returns_seen: 0,
            self_log_shown: false,
            removal_shown: None,
            online: None,
            connecting: false,
            connection_pending: false,
            tor: TorStatus::Off,
            bridges: Bridges::Off,
            backup: Default::default(),
            key_form: None,
            restoring: false,
            remove_asked: None,
            guide_open: false,
            backup_known: false,
            replaced_shown: false,
            backup_file: BackupFile::None,
            restore_error: None,
            roots_error: None,
            roots_pending: false,
            path,
            notice: None,
            notice_chat: None,
            debug: debug.then(DebugStats::default),
            startup_failures: 0,
            appearance: Appearance::default(),
            last_group_server: None,
            saved_appearance: Appearance::default(),
            pending_appearance: VecDeque::new(),
            action_failures: 0,
            unlock_failure: None,
            known_chats: None,
            new_chats: BTreeSet::new(),
            drafts: BTreeMap::new(),
            stored: BTreeMap::new(),
            pending_drafts: BTreeMap::new(),
            kept_chat: None,
            main_chat_visible: true,
            leave_asked: None,
            leaving: BTreeSet::new(),
            left_chat_views: BTreeSet::new(),
            delete_here: None,
            action_pending: false,
            invitation_output: None,
            personal_invitation_pending: None,
            waiting_sends: Vec::new(),
            stored_sends: Vec::new(),
            waiting_next: 0,
            send_previews: BTreeMap::new(),
            failed_sends: BTreeMap::new(),
            group_creation: None,
            contact_on: None,
            generation: 0,
            views: BTreeMap::from([(ViewId::MAIN, ViewState::new(true))]),
            current: ViewId::MAIN,
            sender: ViewId::MAIN,
            next_view: 1,
        }
    }

    fn cur(&self) -> &ViewState {
        self.views
            .get(&self.current)
            .or_else(|| self.views.get(&ViewId::MAIN))
            .expect("the main view always exists")
    }

    fn cur_mut(&mut self) -> &mut ViewState {
        if !self.views.contains_key(&self.current) {
            self.current = ViewId::MAIN;
        }
        self.views.get_mut(&self.current).expect("a view exists")
    }

    /// The main view. A GUI window uses `view_of` with its own ID.
    pub fn view(&self) -> &ViewState {
        &self.views[&ViewId::MAIN]
    }

    pub fn view_mut(&mut self) -> &mut ViewState {
        self.views.get_mut(&ViewId::MAIN).expect("the main view exists")
    }

    /// The view `id`, or the main view when `id` is gone, so that a
    /// window that closes now still draws once.
    pub fn view_in(&self, id: ViewId) -> &ViewState {
        self.views.get(&id).unwrap_or_else(|| self.view())
    }

    pub fn view_of(&self, id: ViewId) -> Option<&ViewState> {
        self.views.get(&id)
    }

    pub fn view_mut_of(&mut self, id: ViewId) -> Option<&mut ViewState> {
        self.views.get_mut(&id)
    }

    /// Binds an asynchronous code to a caller-owned output screen.
    pub fn bind_invitation_output(
        &mut self,
        token: u64,
        view: ViewId,
        chat: ChatId,
    ) -> bool {
        if token == 0
            || !matches!(self.phase, Phase::Open)
            || self
                .view_of(view)
                .is_none_or(|v| v.active.as_ref() != Some(&chat))
        {
            return false;
        }
        self.invitation_output = Some(InvitationOutput {
            token,
            view,
            chat,
            visible: true,
            pending: true,
        });
        true
    }

    /// Hides this code and its late result, without revoking an invite.
    pub fn dismiss_invitation_output(&mut self, token: u64) {
        let Some(mut output) = self.invitation_output.take() else {
            return;
        };
        if output.token != token {
            self.invitation_output = Some(output);
            return;
        }
        output.visible = false;
        if let Some(view) = self.views.get_mut(&output.view) {
            if matches!(view.panel, Panel::Invitation(_)) {
                view.panel = Panel::None;
            }
        }
        if output.pending {
            self.invitation_output = Some(output);
        }
    }

    pub fn add_view(&mut self, auto_select: bool) -> ViewId {
        let id = ViewId(self.next_view);
        self.next_view += 1;
        self.views.insert(id, ViewState::new(auto_select));
        id
    }

    /// A separate context for a chat action form.
    pub fn add_action_view(&mut self, chat: ChatId) -> Option<ViewId> {
        if !self.snapshot.chats.iter().any(|c| c.id == chat) {
            return None;
        }
        let id = self.add_view(false);
        let context = self.views.get_mut(&id)?;
        context.action_context = true;
        context.active = Some(chat);
        Some(id)
    }

    /// True while a chat command waits for its worker result.
    pub fn action_pending(&self) -> bool {
        self.action_pending
    }

    /// A chat-scoped result is visible only in that chat's window.
    pub fn notice_of(&self, view: ViewId) -> Option<&Notice> {
        self.notice.as_ref().filter(|_| {
            self.notice_chat.as_ref().is_none_or(|id| {
                self.active_chat_of(view)
                    .is_some_and(|chat| chat.id == *id)
            })
        })
    }

    /// Removes a view. The main view stays.
    pub fn remove_view(&mut self, id: ViewId) {
        if id == ViewId::MAIN {
            return;
        }
        self.views.remove(&id);
        self.left_chat_views.remove(&id);
        if self.sender == id {
            self.sender = ViewId::MAIN;
        }
        self.drop_unseen_words();
    }

    /// Opens the form for the words of the lost primary.
    fn ask_old_words(&mut self) {
        self.roots_error = None;
        self.cur_mut().panel = Panel::OldWords;
    }

    /// Asks before a new key that loses chats.
    fn ask_loss(&mut self) {
        self.cur_mut().panel = Panel::KeyLoss(crate::recovery::Loss {
            chats: self.backup.without_root,
            copy: self.backup.words_needed,
        });
    }

    /// Shows the words of a new recovery key. `loss`: the person
    /// accepted that the new files cannot bring back some chats.
    fn new_key(&mut self, loss: bool) {
        match crate::recovery::KeyForm::new() {
            Ok(form) => {
                self.key_form = Some(form.with_loss(loss));
                self.cur_mut().panel = Panel::RecoveryKey;
            }
            Err(_) => self.fail("No recovery key could be made"),
        }
    }

    // the words go when their form closes
    fn drop_unseen_words(&mut self) {
        let open =
            |view: &ViewState| matches!(view.panel, Panel::RecoveryKey);
        if !self.views.values().any(open) {
            self.key_form = None;
        }
    }

    /// Whether the worker owes a result for group creation.
    pub fn group_creation_pending(&self) -> bool {
        self.group_creation.is_some()
    }

    /// Keep the user's navigation when the pending group arrives.
    pub fn cancel_group_auto_open(&mut self, view: ViewId) {
        if matches!(self.group_creation, Some(GroupCreation::OpenIn(id)) if id == view)
        {
            self.group_creation = Some(GroupCreation::Background(view));
        }
    }

    /// A successful create or explicit open selected a chat in this view.
    pub fn take_opened_chat(&mut self, view: ViewId) -> bool {
        self.views
            .get_mut(&view)
            .is_some_and(|view| std::mem::take(&mut view.opened_chat))
    }

    pub fn leave_pending(&self, chat: &str) -> bool {
        self.leaving.contains(chat)
    }

    /// A local leave removed the chat shown in this view.
    pub fn take_chat_left(&mut self, view: ViewId) -> bool {
        self.left_chat_views.remove(&view)
    }

    pub fn set_auto_select(&mut self, id: ViewId, on: bool) {
        if let Some(view) = self.views.get_mut(&id) {
            view.auto_select = on;
        }
    }

    /// The view that shows `chat`, if one does.
    pub fn view_showing(&self, chat: &ChatId) -> Option<ViewId> {
        self.views
            .iter()
            .find(|(_, view)| {
                !view.action_context && view.active.as_ref() == Some(chat)
            })
            .map(|(id, _)| *id)
    }

    /// The connection of one chat: the state of its own gateway after
    /// the last sync. A gateway that is not known yet gives the state
    /// of the profile; none before the first sync.
    pub fn chat_online(&self, chat: &ChatView) -> Option<bool> {
        let online = self.online?;
        match crate::text::chat_gateway(&self.snapshot, chat) {
            Some(gateway) => Some(gateway.problem.is_none()),
            None => Some(online),
        }
    }

    /// The question of a delete on this device only, with the name of
    /// its chat; none while no such question waits.
    pub fn delete_here_text(&self) -> Option<String> {
        let id = self.delete_here.as_ref()?;
        let chat = self.snapshot.chats.iter().find(|c| c.id == *id)?;
        let name = clean_text(&chat.label);
        Some(format!(
            "The server of {name} does not answer. Delete {name} on this \
             device only? The other people do not see that you left."
        ))
    }

    pub fn active_chat_of(&self, id: ViewId) -> Option<&ChatView> {
        let chat = self.views.get(&id)?.active.as_ref()?;
        self.snapshot.chats.iter().find(|c| &c.id == chat)
    }

    pub fn take_composer_update_of(
        &mut self,
        id: ViewId,
    ) -> Option<Zeroizing<String>> {
        self.views.get_mut(&id)?.composer_update.take()
    }

    /// The same as `dispatch`, for the view `id`.
    pub fn dispatch_in(
        &mut self,
        id: ViewId,
        action: Action,
    ) -> Vec<Command> {
        if !self.views.contains_key(&id) {
            return Vec::new();
        }
        let was_pending = self.action_pending;
        self.current = id;
        // a yes to a removal comes right after its question
        if !keeps_question(&action) {
            self.remove_asked = None;
        }
        let mut commands = self.dispatch_current(action);
        commands.extend(self.end_guide());
        self.drop_unseen_words();
        if self.action_pending && !was_pending {
            self.sender = id;
        }
        self.current = ViewId::MAIN;
        commands
    }

    /// Ends the guide of a restore when it left the screen, in whatever
    /// way.
    fn end_guide(&mut self) -> Option<Command> {
        let guide =
            |view: &ViewState| matches!(view.panel, Panel::ReturnGuide);
        if !self.guide_open || self.views.values().any(guide) {
            return None;
        }
        self.guide_open = false;
        self.snapshot.guide = Some(false);
        Some(Command::CloseGuide)
    }

    /// Why nobody can write in the active chat, if the person came back
    /// into it on another device. A chat that is newer than the backup
    /// goes on here.
    pub fn closed_text(&self) -> Option<&'static str> {
        crate::recovery::closed_text(self.active_chat()?)
    }

    /// The member and the text of the question before a removal, while
    /// it waits for its yes in the active chat of `view`.
    pub fn removal_question(
        &self,
        view: ViewId,
    ) -> Option<(MemberId, String)> {
        let (chat, member, maker) = self.remove_asked.as_ref()?;
        let shown = self.active_chat_of(view)?;
        let waits = shown.id == *chat
            && shown.unproved.as_ref() == Some(maker)
            && shown.members.iter().any(|one| one.id == *member);
        let text = || crate::recovery::unproved_text(maker);
        waits.then(|| (member.clone(), text()))
    }

    /// The lines of the page of the backups.
    pub fn backup_page(&self) -> Vec<String> {
        crate::recovery::page(&self.backup, unix_now())
    }

    /// The guide as this client shows it now.
    pub fn guide(&self) -> crate::recovery::Guide {
        use crate::recovery::{Guide, OLD_MESSAGES_ONLY, RETURN_GUIDE};
        if self.has_no_server() {
            return Guide { lines: &[OLD_MESSAGES_ONLY], ..RETURN_GUIDE };
        }
        RETURN_GUIDE
    }

    /// The chat list and a chat show: in an open profile, and with no
    /// server when there are restored chats.
    pub fn shows_chats(&self) -> bool {
        matches!(self.phase, Phase::Open | Phase::Reading)
    }

    /// Restored chats show before the setup: nothing connects.
    pub fn has_no_server(&self) -> bool {
        matches!(self.phase, Phase::Reading)
    }

    pub fn active_chat(&self) -> Option<&ChatView> {
        let id = self.cur().active.as_ref()?;
        self.snapshot.chats.iter().find(|chat| &chat.id == id)
    }

    /// The messages waiting for their encrypted outbox writes.
    pub fn send_previews(&self, chat: &str) -> &[LocalSend] {
        self.send_previews.get(chat).map_or(&[], Vec::as_slice)
    }

    fn take_send_preview(
        &mut self,
        chat: &str,
        id: &str,
    ) -> Option<LocalSend> {
        let sends = self.send_previews.get_mut(chat)?;
        let at = sends.iter().position(|send| send.message.id == id)?;
        let send = sends.remove(at);
        if sends.is_empty() {
            self.send_previews.remove(chat);
        }
        Some(send)
    }

    pub fn failed_sends(&self, chat: &str) -> &[LocalSend] {
        self.failed_sends.get(chat).map_or(&[], Vec::as_slice)
    }

    /// Where the user types now, for command suggestions.
    pub fn place(&self) -> Place {
        let chat = self.active_chat();
        Place {
            chat: chat.is_some(),
            group: chat.is_some_and(|chat| chat.kind == GroupKind::Group),
            rights: chat.map_or(Rights(0), |chat| chat.rights),
            approver: chat.is_some_and(approver),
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

    fn member(&mut self, chat: &ChatView, name: &str) -> Option<MemberId> {
        find_member(chat, name).map_err(|text| self.fail(text)).ok()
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
        let asked = self.remove_asked.take();
        self.group_command(Rights::REMOVE, |state, chat| {
            let member = state.resolve(&chat, who)?;
            if let Some(maker) = &chat.unproved {
                let this =
                    Some((chat.id.clone(), member.clone(), maker.clone()));
                if asked != this {
                    state.remove_asked = this;
                    state.fail_in_sheet(crate::recovery::unproved_text(
                        maker,
                    ));
                    state.hint(REMOVE_HINT);
                    return None;
                }
            }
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

    /// An ask (`offer` false) or an offer of access to a member. In a
    /// direct chat the target is the other person.
    fn ask_access(&mut self, who: Who, offer: bool) -> Vec<Command> {
        let Some(chat) = self.active_chat().cloned() else {
            self.fail(SELECT_FIRST);
            return Vec::new();
        };
        // An offer pays from an own server; an ask needs none.
        if offer && (self.no_chat_access() || self.no_registration()) {
            return Vec::new();
        }
        // A person with a registration on the server of the chat has
        // access already: the ask is refused before any request.
        let registered = crate::text::chat_gateway(&self.snapshot, &chat)
            .is_some_and(|gateway| gateway.registered);
        if !offer && registered {
            self.fail(AccessProblem::HasAccess.description());
            return Vec::new();
        }
        let (member, access) = if chat.kind == GroupKind::Direct {
            let Some(peer) = chat.peer_access.clone() else {
                self.fail("The other person is not in this chat yet");
                return Vec::new();
            };
            let fits = match &who {
                Who::Name(name) => {
                    name.is_empty()
                        || chat
                            .label
                            .to_lowercase()
                            .starts_with(&name.to_lowercase())
                }
                Who::Id(id) => *id == peer.id,
            };
            if !fits {
                self.fail("No member has this name");
                return Vec::new();
            }
            (peer.id, peer.access)
        } else {
            if matches!(&who, Who::Name(name) if name.is_empty()) {
                self.fail("Name a member of this group");
                return Vec::new();
            }
            let Some(member) = self.resolve(&chat, who) else {
                return Vec::new();
            };
            let Some(found) = chat.members.iter().find(|m| m.id == member)
            else {
                return Vec::new();
            };
            if found.own {
                self.fail("Choose another member");
                return Vec::new();
            }
            (member, found.access)
        };
        if !access {
            self.fail(AccessProblem::OldPeer.description());
            return Vec::new();
        }
        self.action_pending = true;
        vec![if offer {
            Command::OfferAccess(chat.id, member)
        } else {
            Command::AskAccess(chat.id, member)
        }]
    }

    /// A yes or a no to an ask or an offer to this person. With a name
    /// or an ID, it picks the one; else the oldest open one.
    fn answer_ask(
        &mut self,
        name: Option<Option<String>>,
        id: Option<Token>,
        accept: bool,
    ) -> Vec<Command> {
        let commands = self.answer_ask_inner(name, id, accept);
        if commands.is_empty() {
            self.notice_chat = self.cur().active.clone();
        } else {
            self.notice = None;
            self.notice_chat = None;
        }
        commands
    }

    fn answer_ask_inner(
        &mut self,
        name: Option<Option<String>>,
        id: Option<Token>,
        accept: bool,
    ) -> Vec<Command> {
        let Some(chat) = self.active_chat().cloned() else {
            self.fail(SELECT_FIRST);
            return Vec::new();
        };
        let name = name.flatten().map(|name| name.to_lowercase());
        let mut found: Vec<&AskView> = chat
            .asks
            .iter()
            .filter(|ask| ask.end.is_none() && (ask.offer == ask.mine))
            .filter(|ask| id.as_ref().is_none_or(|id| ask.id == *id))
            .filter(|ask| {
                name.as_ref().is_none_or(|name| {
                    ask.from_name.to_lowercase().starts_with(name)
                })
            })
            .collect();
        found.sort_by_key(|ask| ask.made_at);
        let Some(ask) = found.first().copied() else {
            let elsewhere = self.snapshot.chats.iter().find(|other| {
                other.id != chat.id
                    && other.asks.iter().any(|ask| {
                        ask.end.is_none() && ask.offer == ask.mine
                    })
            });
            match elsewhere {
                Some(other) => {
                    let place = clean_text(&other.label);
                    self.fail(format!(
                        "The ask is in {place}; open it to answer"
                    ));
                }
                None => {
                    self.fail("No ask or offer waits for an answer here")
                }
            }
            return Vec::new();
        };
        let (ask_id, is_offer) = (ask.id.clone(), ask.offer);
        // A yes to an ask spends an invitation of this person.
        if accept
            && !is_offer
            && (self.no_chat_access()
                || self.no_registration()
                || self.no_chat_budget())
        {
            return Vec::new();
        }
        self.action_pending = true;
        vec![Command::AnswerAsk(chat.id, ask_id, accept)]
    }

    /// Ends the open own ask of the active chat.
    fn cancel_ask(&mut self, id: Option<Token>) -> Vec<Command> {
        let Some(chat) = self.active_chat().cloned() else {
            self.fail(SELECT_FIRST);
            return Vec::new();
        };
        let found = chat.asks.iter().find(|ask| {
            ask.end.is_none()
                && !ask.offer
                && ask.mine
                && id.as_ref().is_none_or(|id| ask.id == *id)
        });
        let Some(ask) = found else {
            self.fail("You have no open ask here");
            return Vec::new();
        };
        self.action_pending = true;
        vec![Command::CancelAsk(chat.id, ask.id.clone())]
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
            self.cur_mut().panel = Panel::Verify {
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
        self.take_composer_update_of(ViewId::MAIN)
    }

    /// The next draft write, with coalesced text.
    pub fn take_draft_command(&mut self) -> Option<Command> {
        let id = self.pending_drafts.keys().next()?.clone();
        let text = self.pending_drafts.remove(&id)?;
        self.stored.insert(id.clone(), text.clone());
        Some(Command::Draft(id, text))
    }

    pub(crate) fn set_main_chat_visible(&mut self, visible: bool) {
        self.main_chat_visible = visible;
    }

    /// A write of the main view's screen to the profile, when it changed.
    pub fn take_last_chat_command(&mut self) -> Option<Command> {
        let active = if self.main_chat_visible {
            Some(self.view().active.clone()?)
        } else {
            None
        };
        if self.kept_chat == active {
            return None;
        }
        self.kept_chat.clone_from(&active);
        Some(Command::LastChat(active))
    }

    /// True for a chat that appeared in this run and is not opened yet.
    pub fn is_new(&self, id: &str) -> bool {
        self.new_chats.contains(id)
    }

    // Notes each chat that becomes ready after the first snapshot. A chat
    // from an own contact code appears early, so readiness is the event.
    fn note_new_chats(&mut self, snapshot: &Snapshot) {
        if self.known_chats.is_none() {
            self.kept_chat = snapshot.last_chat.clone();
        }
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
            self.say(format!("New chat with {label}"));
            if let Some(notice) = &mut self.notice {
                notice.hint = Some("Ctrl-O opens chats");
            }
        }
    }

    pub fn other_unread(&self) -> Unread {
        self.other_unread_of(ViewId::MAIN)
    }

    /// The unread messages of a chat for a view. A chat that the person
    /// reads now has none: its read mark waits for the worker, and a
    /// count until then would only flash.
    pub fn shown_unread(&self, chat: &ChatView) -> usize {
        let read = self.views.iter().any(|(id, view)| {
            view.reading
                && view.active.as_ref() == Some(&chat.id)
                && (*id != ViewId::MAIN || self.main_chat_visible)
        });
        if read {
            0
        } else {
            chat.unread
        }
    }

    /// The unread chats that the view `id` does not show.
    pub fn other_unread_of(&self, id: ViewId) -> Unread {
        let active = self.views.get(&id).and_then(|v| v.active.as_ref());
        let mut others = self
            .snapshot
            .chats
            .iter()
            .filter(|chat| Some(&chat.id) != active)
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

    /// A new link request opens the devices panel with its code: the
    /// person must compare the code before a confirm.
    fn note_link_request(&mut self, snapshot: &Snapshot) {
        let request = |shot: &Snapshot| {
            shot.link.as_ref().and_then(|link| link.request.clone())
        };
        let Some((name, sas)) = request(snapshot) else { return };
        if request(&self.snapshot).as_ref()
            == Some(&(name.clone(), sas.clone()))
        {
            return;
        }
        self.cur_mut().panel = Panel::Devices;
        self.say(format!(
            "{} wants to link. Compare this code on both devices: {}",
            clean_text(&name),
            clean_text(&sas)
        ));
    }

    /// A new ask or offer to this person shows a notice with the
    /// commands that answer it.
    fn note_asks(&mut self, snapshot: &Snapshot) {
        let waits =
            |ask: &AskView| ask.end.is_none() && ask.offer == ask.mine;
        let known = |id: &Token| {
            self.snapshot
                .chats
                .iter()
                .flat_map(|chat| &chat.asks)
                .any(|ask| ask.id == *id)
        };
        let new = snapshot.chats.iter().find_map(|chat| {
            let ask =
                chat.asks.iter().find(|a| waits(a) && !known(&a.id))?;
            Some((chat, ask))
        });
        let Some((chat, ask)) = new else { return };
        let who = clean_text(&ask.from_name);
        let place = clean_text(&chat.label);
        let problem = (!ask.offer)
            .then(|| crate::text::accept_problem(snapshot, chat))
            .flatten();
        let text = match (&problem, ask.offer) {
            (_, true) => format!("{who} offers you access in {place}"),
            (None, _) => {
                format!("{who} asks for access to the server in {place}")
            }
            (Some(problem), _) => format!(
                "{who} asks for access to the server in {place}. {problem}"
            ),
        };
        self.say(text);
        if let Some(notice) = &mut self.notice {
            // an accept that cannot work is not offered
            notice.hint = Some(if problem.is_some() {
                REFUSE_HINT
            } else {
                ACCESS_HINT
            });
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.notice_chat = None;
        self.notice = Some(Notice {
            text: text.into(),
            error: false,
            hint: None,
            in_sheet: false,
        });
    }

    fn selected_creation_server(
        &mut self,
        id: im_core::client::GatewayId,
        invitation: bool,
    ) -> bool {
        let problem = match crate::servers::choose(
            &self.snapshot.gateways,
            Some(id),
        ) {
            Ok(server) => {
                if invitation {
                    crate::servers::invitation_problem(server)
                } else {
                    crate::servers::creation_problem(server)
                }
            }
            Err(problem) => Some(problem),
        };
        if let Some(problem) = problem {
            self.fail(problem);
            return false;
        }
        true
    }

    fn create_direct_on(
        &mut self,
        id: im_core::client::GatewayId,
        new: im_core::client::NewDirect,
        invitation: bool,
    ) -> Vec<Command> {
        if let Some(problem) = crate::text::new_direct_problem(&new) {
            self.fail(problem);
            return Vec::new();
        }
        if !self.selected_creation_server(id, invitation) {
            return Vec::new();
        }
        self.action_pending = true;
        self.contact_on = self
            .snapshot
            .gateways
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.clone());
        vec![if invitation {
            Command::CreateInvitationOn(id, new)
        } else {
            Command::CreateContactOn(id, new)
        }]
    }

    fn ambiguous_creation_server(&mut self) -> bool {
        if self.snapshot.gateways.iter().filter(|g| g.can_create).count()
            > 1
        {
            self.fail(im_core::client::CHOOSE_SERVER_TEXT);
            return true;
        }
        false
    }

    /// A profile with no access on its home gateway: an action that
    /// makes a log answers with the no-access text and sends nothing.
    /// An enrolled profile has access before it has a self group.
    fn no_access(&mut self) -> bool {
        if self.snapshot.gateways.iter().any(|g| g.can_create)
            || (self.snapshot.gateways.is_empty()
                && self.snapshot.has_access)
        {
            return false;
        }
        self.fail(AccessProblem::NoAccess.description());
        true
    }

    /// A device link needs a self group, which an enrolled profile has
    /// not made yet.
    fn no_self_group(&mut self) -> bool {
        if self.snapshot.has_self {
            return false;
        }
        self.fail(AccessProblem::NoAccess.description());
        true
    }

    /// The active chat has no access on its gateway: an invitation
    /// would make a log.
    fn no_chat_access(&mut self) -> bool {
        if self.active_chat().is_none_or(|chat| chat.can_create) {
            return false;
        }
        self.fail(AccessProblem::NoAccess.description());
        true
    }

    /// The gateway of the active chat has access but no registration of
    /// this profile (it started by enrollment): it has no invitations.
    /// An unknown gateway counts as registered.
    fn no_registration(&mut self) -> bool {
        let Some(chat) = self.active_chat() else { return false };
        let registered = self
            .snapshot
            .gateways
            .iter()
            .find(|gateway| gateway.name == chat.gateway)
            .is_none_or(|gateway| gateway.registered);
        if registered {
            return false;
        }
        self.fail(AccessProblem::NoRegistration.description());
        true
    }

    /// A yes to an ask spends one invitation on the gateway of the
    /// active chat. A balance of 0 is refused here, before the worker;
    /// a balance that is not known yet blocks nothing.
    fn no_chat_budget(&mut self) -> bool {
        let Some(chat) = self.active_chat() else { return false };
        let Some(gateway) =
            crate::text::chat_gateway(&self.snapshot, chat)
        else {
            return false;
        };
        let Some(text) = crate::text::budget_problem(gateway) else {
            return false;
        };
        self.fail(text);
        true
    }

    /// Validate the sole eligible server of a legacy invitation action.
    fn no_invitation(&mut self) -> bool {
        if self.snapshot.gateways.is_empty() {
            return false;
        }
        let problem =
            match crate::servers::choose(&self.snapshot.gateways, None) {
                Ok(server) => crate::servers::invitation_problem(server),
                Err(problem) => Some(problem),
            };
        if let Some(problem) = problem {
            self.fail(problem);
            return true;
        }
        false
    }

    /// The terminal view adds a command to some shared texts.
    fn hint_for(&mut self, message: &str) {
        let hint = if message == Problem::EnrollmentRejected.description()
        {
            ENROLL_HINT
        } else if message == crate::worker::ACTION_FAILED {
            STATUS_HINT
        } else {
            return;
        };
        if let Some(notice) = &mut self.notice {
            notice.hint = Some(hint);
        }
    }

    fn fail(&mut self, text: impl Into<String>) {
        self.notice_chat = None;
        self.notice = Some(Notice {
            text: text.into(),
            error: true,
            hint: None,
            in_sheet: false,
        });
    }

    /// An error that the open sheet shows by itself.
    fn fail_in_sheet(&mut self, text: impl Into<String>) {
        self.fail(text);
        if let Some(notice) = self.notice.as_mut() {
            notice.in_sheet = true;
        }
    }

    /// The terminal command that goes with the notice.
    fn hint(&mut self, hint: &'static str) {
        if let Some(notice) = self.notice.as_mut() {
            notice.hint = Some(hint);
        }
    }

    fn select(&mut self, id: ChatId) {
        let view = self.current;
        self.select_in(view, id);
    }

    // A chat shows in one view at most, so other views let it go.
    fn select_in(&mut self, view: ViewId, id: ChatId) {
        // the question of a delete on this device only is for its chat.
        if self.delete_here.as_ref().is_some_and(|chat| *chat != id) {
            self.delete_here = None;
        }
        self.remove_asked = None;
        for (other, state) in self.views.iter_mut() {
            if *other != view
                && !state.action_context
                && state.active.as_ref() == Some(&id)
            {
                state.clear();
            }
        }
        let draft = Zeroizing::new(self.draft(&id).to_owned());
        let marker = self
            .snapshot
            .chats
            .iter()
            .find(|chat| chat.id == id)
            .and_then(|chat| chat.first_unread);
        self.new_chats.remove(&id);
        let Some(state) = self.views.get_mut(&view) else {
            return;
        };
        state.clear();
        state.composer_update = Some(draft);
        state.active = Some(id);
        state.new_marker = marker;
    }

    // The first chat that no view shows.
    fn free_chat(&self) -> Option<ChatId> {
        self.snapshot
            .chats
            .iter()
            .find(|chat| self.view_showing(&chat.id).is_none())
            .map(|chat| chat.id.clone())
    }

    /// The notices of the self log, of a lost removal, and of a return
    /// on another device that did not show yet. A snapshot of another
    /// event can turn a field on first, so the shown marks are kept
    /// apart from the snapshot.
    fn profile_notes(&mut self, snapshot: &Snapshot) -> Vec<String> {
        let mut notes = Vec::new();
        if let Some(device) = &snapshot.removal_lost {
            if self.removal_shown.as_ref() != Some(device) {
                notes.push(removal_lost_text(device));
                self.removal_shown = Some(device.clone());
            }
        }
        if snapshot.self_log_closed && !self.self_log_shown {
            notes.push(SELF_LOG_CLOSED_TEXT.to_owned());
            self.self_log_shown = true;
        }
        if snapshot.replaced && !self.replaced_shown {
            notes.push(Problem::Replaced.description().to_owned());
            self.replaced_shown = true;
        }
        notes
    }

    fn adopt(&mut self, snapshot: Snapshot) {
        // a field that is off again shows its notice when it turns on
        if !snapshot.self_log_closed {
            self.self_log_shown = false;
        }
        if snapshot.removal_lost.is_none() {
            self.removal_shown = None;
        }
        self.generation = self.generation.wrapping_add(1);
        self.note_link_request(&snapshot);
        self.note_asks(&snapshot);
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
        self.drop_stored_sends();
        self.show_waiting_sends();
        self.failed_sends.retain(|id, _| {
            self.snapshot.chats.iter().any(|chat| &chat.id == id)
        });
        let ids: Vec<ViewId> = self.views.keys().copied().collect();
        for id in ids {
            if self.active_chat_of(id).is_none() {
                let view = self.views.get_mut(&id).expect("listed view");
                view.clear();
                if view.auto_select {
                    if let Some(chat) = self.free_chat() {
                        self.select_in(id, chat);
                    }
                }
            }
            let marker =
                self.active_chat_of(id).and_then(|chat| chat.first_unread);
            let view = self.views.get_mut(&id).expect("listed view");
            if view.new_marker.is_none() {
                view.new_marker = marker;
            }
        }
    }

    /// Applies a worker event. A panel or a selection that the event
    /// gives goes to the view that sent the action.
    pub fn apply(&mut self, event: Event) {
        self.current = self.sender;
        self.apply_current(event);
        self.current = ViewId::MAIN;
    }

    pub(crate) fn preview_settings_background(
        &mut self,
        color: Option<u32>,
    ) {
        self.settings_background = Some(color);
        self.refresh_appearance();
    }

    fn refresh_appearance(&mut self) {
        self.appearance.clone_from(&self.saved_appearance);
        for (chat, field, color) in &self.pending_appearance {
            self.appearance.set(chat.as_deref(), *field, *color);
        }
        if let Some(color) = self.settings_background {
            self.appearance.set(None, AppearanceField::Background, color);
        }
    }

    fn apply_current(&mut self, event: Event) {
        match event {
            Event::NativeSettings { view, request, result } => {
                let bridges =
                    self.settings_bridges_pending == Some((view, request));
                if !bridges
                    && self.settings_pending != Some((view, request))
                {
                    return;
                }
                if bridges {
                    self.settings_bridges_pending = None;
                } else {
                    self.settings_pending = None;
                    self.settings_background = None;
                    self.refresh_appearance();
                }
                let result = result.map(|applied| {
                    self.adopt(applied.snapshot);
                    if let Some(appearance) = applied.appearance {
                        self.saved_appearance = appearance;
                        self.refresh_appearance();
                    }
                    if let Some(bridges) = applied.bridges {
                        self.bridges = bridges;
                    }
                    applied.code
                });
                if let Some(output) = self.views.get_mut(&view) {
                    let result = result.map(|code| {
                        if let Some(code) = code {
                            output.settings_code = Some((request, code));
                        }
                    });
                    if bridges {
                        output.settings_bridge_error = result.err();
                    } else {
                        output.settings_result = Some(
                            crate::native_settings::SettingsCompletion {
                                request,
                                result,
                            },
                        );
                    }
                }
            }
            Event::AccessAnswerFailed(chat, message) => {
                self.apply_current(Event::Failed(false, message));
                self.notice_chat = Some(chat);
            }
            Event::NeedsSetup => {
                self.phase = Phase::NeedsSetup;
                self.say("Complete the service setup");
            }
            Event::GroupServerSaved(id, result) => {
                if let Err(problem) = result {
                    if self.last_group_server == Some(id) {
                        self.last_group_server = None;
                    }
                    self.fail(problem);
                }
            }
            Event::ServerRemoved(id, snapshot) => {
                self.adopt(snapshot);
                if self.last_group_server == Some(id) {
                    self.last_group_server = None;
                }
                self.action_pending = false;
                self.say("Server removed from this device");
            }
            Event::Appearance(appearance) => {
                if !matches!(self.phase, Phase::Open) {
                    self.last_group_server =
                        appearance.last_group_server();
                }
                self.saved_appearance = appearance;
                self.refresh_appearance();
            }
            Event::AppearanceSaved(result) => {
                self.pending_appearance.pop_front();
                match result {
                    Ok(appearance) => self.saved_appearance = appearance,
                    Err(problem) => self.fail(problem),
                }
                self.refresh_appearance();
            }
            Event::Ready(snapshot) => {
                self.connection_pending = true;
                self.phase = Phase::Open;
                // a return of before the open shows no notice
                self.returns_seen = snapshot
                    .returns
                    .iter()
                    .map(|r| r.at)
                    .max()
                    .unwrap_or(0);
                // a self log that stays closed shows at each open, and
                // a lost removal that showed no notice yet
                self.self_log_shown = false;
                self.removal_shown = None;
                self.replaced_shown = false;
                self.restoring = false;
                let notes = self.profile_notes(&snapshot);
                let guide = snapshot.guide == Some(true);
                self.adopt(snapshot);
                self.notice = None;
                if let (true, Some(view)) =
                    (guide, self.views.get_mut(&ViewId::MAIN))
                {
                    view.panel = Panel::ReturnGuide;
                    self.guide_open = true;
                }
                if !notes.is_empty() {
                    self.fail(notes.join(" "));
                }
            }
            Event::Update(snapshot, online) => {
                self.connection_pending = false;
                let removed = snapshot.removed && !self.snapshot.removed;
                let seen = self.returns_seen;
                let mut notes = self.profile_notes(&snapshot);
                notes.extend(
                    snapshot
                        .returns
                        .iter()
                        .filter(|r| r.at > seen)
                        .map(|r| returned_text(&r.device, &r.chat)),
                );
                if let Some(at) =
                    snapshot.returns.iter().map(|r| r.at).max()
                {
                    self.returns_seen = seen.max(at);
                }
                self.adopt(snapshot);
                self.online = Some(online);
                if removed {
                    self.fail(REMOVED_TEXT);
                } else if !notes.is_empty() {
                    self.fail(notes.join(" "));
                }
            }
            Event::PersonalInvitationReady(
                view,
                request,
                code,
                snapshot,
            ) => {
                self.finish_personal_invitation(
                    view,
                    request,
                    Ok((code, snapshot)),
                );
            }
            Event::PersonalInvitationFailed(view, request, error) => {
                self.finish_personal_invitation(view, request, Err(error));
            }
            Event::Invitation(text, snapshot) => {
                self.adopt(snapshot);
                if let Some(mut output) = self.invitation_output.take() {
                    output.pending = false;
                    if output.visible && matches!(self.phase, Phase::Open)
                    {
                        if let Some(view) =
                            self.views.get_mut(&output.view).filter(|v| {
                                v.active.as_ref() == Some(&output.chat)
                            })
                        {
                            view.panel = Panel::Invitation(text);
                            self.invitation_output = Some(output);
                        }
                    }
                } else {
                    self.cur_mut().panel = Panel::Invitation(text);
                }
                self.action_pending = false;
                if let Some(server) = self.contact_on.take() {
                    self.say(format!("Code made on {server}"));
                }
            }
            // a code of a known group opens its chat; nothing is sent.
            Event::LinkDone(accept, name, snapshot) => {
                self.adopt(snapshot);
                self.action_pending = false;
                let name = clean_text(&name);
                self.say(if accept {
                    format!("{name} is linked; it joins your chats soon")
                } else {
                    format!("{name} was not linked")
                });
            }
            Event::LinkFailed(view, message) => {
                let mut in_sheet = false;
                if let Some(state) = self.views.get_mut(&view) {
                    state.link_pending = false;
                    state.link_error = Some(message);
                    in_sheet = matches!(state.panel, Panel::LinkPassword);
                }
                self.apply_current(Event::Failed(false, message));
                // the person can close the sheet before the answer
                if let Some(notice) = self.notice.as_mut() {
                    notice.in_sheet = in_sheet;
                }
            }
            Event::LinkCode(view, _, snapshot) => {
                self.adopt(snapshot);
                if let Some(state) = self.views.get_mut(&view) {
                    state.link_pending = false;
                    state.link_error = None;
                    state.panel = Panel::Devices;
                }
                self.action_pending = false;
            }
            Event::LinkSas(_, snapshot) => {
                self.adopt(snapshot);
                self.cur_mut().panel = Panel::Devices;
                self.action_pending = false;
            }
            Event::Imported(chat, snapshot) => {
                self.adopt(snapshot);
                let found = self
                    .snapshot
                    .chats
                    .iter()
                    .find(|c| c.id == chat)
                    .map(|c| (c.kind, c.setup));
                self.select(chat);
                self.action_pending = false;
                self.say(match found {
                    Some((GroupKind::Group, Setup::Ready)) => {
                        "You are in this group already; it is open"
                    }
                    Some((GroupKind::Group, _)) => {
                        "Waiting to join the group; a link needs approval"
                    }
                    _ => "Invitation accepted; setup pending",
                });
            }
            Event::SendFailed(chat, text, problem) => {
                self.take_waiting_send(&chat, &text);
                self.snapshot.chats.iter_mut().for_each(|chat| {
                    chat.messages.retain(|m| !m.id.starts_with(WAITING))
                });
                self.show_waiting_sends();
                if self.draft(&chat).is_empty() {
                    self.drafts.insert(chat.clone(), text.clone());
                    if let Some(view) = self.view_showing(&chat) {
                        let state = self.views.get_mut(&view);
                        let state = state.expect("a shown view");
                        state.composer_update = Some(text);
                    }
                }
                self.fail(problem);
            }
            Event::Sent(chat, text, snapshot) => {
                self.take_waiting_send(&chat, &text);
                // The worker cleared the stored draft with the send.
                if self.stored.get(&chat).is_some_and(|s| *s == text) {
                    let empty = Zeroizing::new(String::new());
                    self.stored.insert(chat.clone(), empty);
                }
                self.adopt(snapshot);
                if let Some(view) = self.view_showing(&chat) {
                    let state = self.views.get_mut(&view);
                    let state = state.expect("a shown view");
                    state.at_bottom = true;
                    state.new_marker = None;
                }
            }
            Event::SendStored(chat, text) => {
                let found = self
                    .waiting_sends
                    .iter()
                    .find(|row| self.waits(row, &chat, &text))
                    .map(|row| row.id.clone());
                self.stored_sends.extend(found);
                // The worker cleared the stored draft with the send.
                if self.stored.get(&chat).is_some_and(|s| *s == text) {
                    self.stored
                        .insert(chat, Zeroizing::new(String::new()));
                }
                self.fail(SEND_STORED);
            }
            Event::PreviewStored(chat, id) => {
                if self
                    .send_previews(&chat)
                    .iter()
                    .any(|send| send.message.id == id)
                {
                    self.stored_sends.push(id);
                }
                self.fail(SEND_STORED);
            }
            Event::PreviewSent(chat, id, snapshot) => {
                self.take_send_preview(&chat, &id);
                self.adopt(snapshot);
            }
            Event::Verified(snapshot) => {
                self.adopt(snapshot);
                self.cur_mut().panel = Panel::None;
                self.action_pending = false;
                self.say("Displayed identity code verified locally");
            }
            Event::Changed(text, snapshot) => {
                self.adopt(snapshot);
                self.action_pending = false;
                self.say(text);
            }
            Event::ChatLeft(chat, text, snapshot) => {
                self.leaving.remove(&chat);
                if let Some(view) = self.view_showing(&chat) {
                    self.left_chat_views.insert(view);
                }
                self.adopt(snapshot);
                self.action_pending = false;
                self.say(text);
            }
            Event::LeaveFailed(chat, message) => {
                self.leaving.remove(&chat);
                self.apply_current(Event::Failed(false, message));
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
            Event::Opened(chat, snapshot) => {
                self.adopt(snapshot);
                self.select(chat);
                self.cur_mut().opened_chat = true;
                self.action_pending = false;
            }
            Event::Created(chat, snapshot) => {
                let creation = self.group_creation.take();
                self.adopt(snapshot);
                if let Some(creation) = creation {
                    let (view, open) = match creation {
                        GroupCreation::OpenIn(view) => (view, true),
                        GroupCreation::Background(view) => (view, false),
                    };
                    if let Some(target) = self.views.get_mut(&view) {
                        target.group_creation_result =
                            Some(Ok(chat.clone()));
                        if open {
                            self.select_in(view, chat.clone());
                            self.views
                                .get_mut(&view)
                                .unwrap()
                                .opened_chat = true;
                        }
                    }
                }
                self.action_pending = false;
                let text = match self
                    .snapshot
                    .chats
                    .iter()
                    .find(|c| c.id == chat)
                    .map(|c| &c.gateway)
                {
                    Some(server) => format!(
                        "Group created on {server}; add people with an \
                         invitation"
                    ),
                    None => "Group created; add people with an \
                             invitation"
                        .to_owned(),
                };
                self.say(text);
                if let Some(notice) = &mut self.notice {
                    notice.hint = Some(GROUP_HINT);
                }
            }
            Event::Renamed(snapshot) => {
                self.adopt(snapshot);
                self.action_pending = false;
                self.say("Chat renamed on this device");
            }
            Event::Read(snapshot) => {
                self.adopt(snapshot);
                self.views
                    .values_mut()
                    .for_each(|v| v.read_pending = false);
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
                self.views
                    .values_mut()
                    .for_each(|v| v.read_pending = false);
                self.fail(message);
                self.hint_for(message);
            }
            Event::GroupCreationFailed(message) => {
                if let Some(
                    GroupCreation::OpenIn(view)
                    | GroupCreation::Background(view),
                ) = self.group_creation.take()
                {
                    if let Some(view) = self.views.get_mut(&view) {
                        view.group_creation_result = Some(Err(message));
                    }
                }
                self.apply_current(Event::Failed(false, message));
            }
            Event::PreviewSendFailed(chat, id) => {
                if let Some(mut send) = self.take_send_preview(&chat, &id)
                {
                    send.message.delivery = Delivery::Failed;
                    send.after = self
                        .snapshot
                        .chats
                        .iter()
                        .find(|item| item.id == chat)
                        .and_then(|item| item.messages.last())
                        .map(|message| message.id.clone());
                    self.failed_sends
                        .entry(chat.clone())
                        .or_default()
                        .push(send);
                    if self.draft(&chat).is_empty()
                        && self.send_previews(&chat).is_empty()
                    {
                        self.pending_drafts
                            .insert(chat, Zeroizing::new(String::new()));
                    }
                    self.generation = self.generation.wrapping_add(1);
                }
            }
            Event::Failed(startup, message) => {
                if self
                    .invitation_output
                    .as_ref()
                    .is_some_and(|output| output.pending)
                {
                    self.invitation_output = None;
                }
                if let Some(debug) = self.debug.as_mut() {
                    if debug.errors.len() == MAX_DEBUG_ERRORS {
                        debug.errors.pop_front();
                    }
                    debug.errors.push_back(message);
                }
                if !startup {
                    self.action_failures += 1;
                }
                if startup {
                    self.startup_failures += 1;
                    self.phase =
                        Phase::Locked { first: self.first_start() };
                }
                self.action_pending = false;
                self.views
                    .values_mut()
                    .for_each(|v| v.read_pending = false);
                self.fail(message);
                self.hint_for(message);
            }
            Event::UnlockFailed(failure) => {
                let message = match failure {
                    UnlockFailure::Busy => BUSY_TEXT,
                    _ => failure
                        .setup_description()
                        .unwrap_or("Unlock or setup failed"),
                };
                self.unlock_failure = Some(failure);
                self.apply(Event::Failed(true, message));
            }
            Event::ServerDown(chat) => {
                self.leaving.remove(&chat);
                self.action_pending = false;
                self.delete_here = Some(chat);
                let text = self.delete_here_text().unwrap_or_default();
                self.say(text);
                if let Some(notice) = &mut self.notice {
                    notice.hint = Some(DELETE_HERE_HINT);
                }
            }
            Event::Locked => {
                for view in self.views.values_mut() {
                    view.link_pending = false;
                    view.link_error = None;
                }
                let profile_generation = self
                    .profile_generation
                    .checked_add(1)
                    .expect("profile generations exhausted");
                let generation = self.generation.wrapping_add(1);
                *self = Self::new(
                    self.first_start(),
                    self.path.clone(),
                    self.debug.is_some(),
                );
                self.generation = generation;
                self.profile_generation = profile_generation;
            }
            Event::Connecting(active) => self.connecting = active,
            Event::NetworkResumed(_) => {}
            Event::Stopped => {
                self.connecting = false;
                self.connection_pending = false;
                self.phase = Phase::Stopped;
            }
            Event::Tor(status) => self.tor = status,
            Event::Bridges(bridges) => self.bridges = bridges,
            Event::Backup(view) => {
                // the first view of a session is no news
                let first_file = self.backup_known
                    && view.destroy_old
                    && !view.keep_old
                    && !self.backup.destroy_old;
                self.backup_known = true;
                self.backup = view;
                if first_file {
                    use crate::recovery::{DESTROY_OLD, WRITTEN};
                    self.say(format!("{WRITTEN}. {DESTROY_OLD}"));
                }
            }
            Event::BackupFile(file) => {
                // the person left before the file was there
                if self.backup_file == BackupFile::Writing {
                    self.backup_file = match file {
                        Ok(path) => BackupFile::Ready(path),
                        Err(problem) => BackupFile::Failed(
                            crate::recovery::problem_text(problem),
                        ),
                    };
                }
            }
            Event::Restored(chats) => {
                let back = match chats.len() {
                    1 => "1 chat is back. You can read it".to_owned(),
                    count => format!(
                        "{count} chats are back. You can read them"
                    ),
                };
                let mut snapshot = self.snapshot.clone();
                snapshot.chats = chats;
                self.phase = Phase::Reading;
                self.adopt(snapshot);
                self.say(back);
                self.hint(SETUP_HINT);
                if std::mem::take(&mut self.restoring) {
                    if let Some(view) = self.views.get_mut(&ViewId::MAIN) {
                        view.panel = Panel::ReturnGuide;
                    }
                }
            }
            Event::RestoredDeleted(chats) => {
                self.action_pending = false;
                let empty = chats.is_empty();
                let mut snapshot = self.snapshot.clone();
                snapshot.chats = chats;
                self.adopt(snapshot);
                if empty {
                    self.phase = Phase::NeedsSetup;
                }
                self.say("Chat deleted on this device");
            }
            Event::RootsTaken(Ok(roots)) => {
                self.roots_pending = false;
                self.roots_error = None;
                for view in self.views.values_mut() {
                    if matches!(view.panel, Panel::OldWords) {
                        view.panel = Panel::None;
                    }
                }
                self.say(crate::recovery::roots_text(roots));
            }
            Event::RootsTaken(Err(problem)) => {
                self.roots_pending = false;
                self.roots_error = Some(problem.to_owned());
                // an open form takes input again
                self.action_failures += 1;
                let form = |view: &ViewState| {
                    matches!(view.panel, Panel::OldWords)
                };
                if self.views.values().any(form) {
                    self.fail_in_sheet(problem);
                } else {
                    self.fail(problem);
                }
            }
            Event::RestoreFailed(problem) => {
                self.restoring = false;
                self.restore_error = Some(problem);
                // an open form takes input again
                self.action_failures += 1;
                self.fail_in_sheet(problem);
            }
        }
    }

    fn edit_draft(&mut self, text: Zeroizing<String>) {
        let same_join =
            self.cur().join_confirm.as_ref().is_some_and(|c| {
                matches!(commands::parse(&text),
                Parsed::Run(Action::Join(code, note))
                    if code == c.code && note == c.note)
            });
        if !same_join {
            self.cur_mut().join_confirm = None;
        }
        let Some(id) = self.cur().active.clone() else {
            return;
        };
        let confirm = &mut self.cur_mut().code_confirm;
        if confirm
            .as_ref()
            .is_some_and(|c| c.text.as_str() != text.as_str())
        {
            *confirm = None;
        }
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

    /// Adds each waiting text to the end of its chat in the snapshot, as
    /// a queued own message, when the snapshot does not show it yet.
    fn show_waiting_sends(&mut self) {
        for waiting in &self.waiting_sends {
            let chat = self
                .snapshot
                .chats
                .iter_mut()
                .find(|c| c.id == waiting.chat);
            let Some(chat) = chat else {
                continue;
            };
            if chat.messages.iter().any(|m| m.id == waiting.id) {
                continue;
            }
            chat.messages.push(MessageView {
                id: waiting.id.clone(),
                outgoing: true,
                text: waiting.text.to_string(),
                timestamp: waiting.timestamp,
                delivery: Delivery::Queued,
                sender: None,
                sender_id: None,
                sender_own_name: None,
                sender_clash: false,
                deleted: false,
                can_delete: false,
                event: None,
            });
        }
    }

    /// Drops the oldest waiting send of this text in this chat.
    fn take_waiting_send(&mut self, chat: &ChatId, text: &str) {
        let found = self
            .waiting_sends
            .iter()
            .position(|w| self.waits(w, chat, text));
        if let Some(index) = found {
            self.waiting_sends.remove(index);
        }
    }

    // A folder that cannot be read is not a first start: the unlock names
    // the reason.
    fn first_start(&self) -> bool {
        profile_exists(&self.path).is_ok_and(|exists| !exists)
    }

    // A row whose text is stored waits for a snapshot, not for the worker.
    fn waits(&self, row: &WaitingSend, chat: &str, text: &str) -> bool {
        row.chat == chat
            && row.text.as_str() == text
            && !self.stored_sends.contains(&row.id)
    }

    fn drop_stored_sends(&mut self) {
        let stored = std::mem::take(&mut self.stored_sends);
        self.waiting_sends.retain(|row| !stored.contains(&row.id));
        self.send_previews.retain(|_, sends| {
            sends.retain(|send| !stored.contains(&send.message.id));
            !sends.is_empty()
        });
    }

    fn send(
        &mut self,
        text: Zeroizing<String>,
        preview: bool,
    ) -> Vec<Command> {
        let Some(chat) = self.active_chat() else {
            self.fail(SELECT_FIRST);
            return Vec::new();
        };
        let id = chat.id.clone();
        if self.leave_pending(&id) {
            return Vec::new();
        }
        let verification = chat.verification;
        let setup = chat.setup;
        let refused = chat.kind == GroupKind::Group
            && !chat.rights.has(Rights::SEND);
        if text.trim().is_empty()
            || preview && self.draft(&id) != text.as_str()
        {
            return Vec::new();
        }
        self.drafts.insert(id.clone(), text.clone());
        if let Some(text) = self.closed_text() {
            self.fail(text);
            return Vec::new();
        }
        if verification == Verification::KeyChanged {
            self.fail("Identity changed; sending is blocked");
            return Vec::new();
        }
        if setup != Setup::Ready {
            self.fail(if setup == Setup::Expired {
                "This chat is closed; draft kept"
            } else {
                "Setup pending; draft kept"
            });
            return Vec::new();
        }
        if refused {
            self.fail(NOT_ALLOWED);
            return Vec::new();
        }
        if text.trim().len() > MAX_TEXT {
            self.fail(format!("Message is above {MAX_TEXT} bytes"));
            return Vec::new();
        }
        if self.waits_for_confirm(&text) {
            return Vec::new();
        }
        // The checks above keep the typed text as the draft; the message
        // goes with no spaces and empty lines at its ends.
        let text = Zeroizing::new(text.trim().to_owned());
        let command = if preview {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let preview_id = format!(":send-preview-{}", self.generation);
            self.send_previews.entry(id.clone()).or_default().push(
                LocalSend {
                    after: None,
                    message: MessageView {
                        id: preview_id.clone(),
                        outgoing: true,
                        text: text.to_string(),
                        timestamp,
                        delivery: Delivery::Queued,
                        sender: None,
                        sender_id: None,
                        sender_own_name: None,
                        sender_clash: false,
                        deleted: false,
                        can_delete: false,
                        event: None,
                    },
                },
            );
            self.generation = self.generation.wrapping_add(1);
            let empty = Zeroizing::new(String::new());
            self.drafts.insert(id.clone(), empty.clone());
            self.stored.insert(id.clone(), empty.clone());
            self.cur_mut().composer_update = Some(empty);
            Command::PreviewSend(id.clone(), preview_id, text.clone())
        } else {
            Command::Send(id.clone(), text.clone())
        };
        self.pending_drafts.remove(&id);
        // A text with a code is never stored as a draft.
        let draft = if is_command_text(&text) {
            Zeroizing::new(String::new())
        } else {
            text.clone()
        };
        if preview {
            return vec![Command::Draft(id, draft), command];
        }
        self.stored.insert(id.clone(), draft.clone());
        // The text shows at once and the composer is free for the next
        // one; the worker can be in a sync for a while.
        let empty = Zeroizing::new(String::new());
        self.drafts.insert(id.clone(), empty.clone());
        let view = self.cur_mut();
        view.composer_update = Some(empty);
        view.at_bottom = true;
        view.new_marker = None;
        self.waiting_sends.push(WaitingSend {
            chat: id.clone(),
            text: text.clone(),
            id: format!("{WAITING}{}", self.waiting_next),
            timestamp: unix_now(),
        });
        self.waiting_next += 1;
        self.show_waiting_sends();
        vec![Command::Draft(id, draft), command]
    }

    /// True when a text with a code must not go yet: a device link code
    /// never goes; a chat code or a right code goes at the second send
    /// of the same text, or at once with the warning off.
    fn waits_for_confirm(&mut self, text: &Zeroizing<String>) -> bool {
        let Some(kind) = commands::secret_kind(text) else {
            return false;
        };
        if let Some(reason) = commands::never_sent(kind) {
            self.cur_mut().code_confirm = None;
            self.fail(reason);
            return true;
        }
        let Some(chat) = self.active_chat() else {
            return true;
        };
        let id = chat.id.clone();
        let confirmed =
            self.cur_mut().code_confirm.take().is_some_and(|c| {
                c.chat == id && c.text.as_str() == text.as_str()
            });
        if confirmed || !self.snapshot.code_warning {
            return false;
        }
        let Some(chat) = self.active_chat() else {
            return true;
        };
        let members = (chat.kind == GroupKind::Group)
            .then(|| chat.members.iter().filter(|m| !m.own).count());
        let label = clean_text(&chat.label);
        let Some(warning) = commands::code_warning(kind, &label, members)
        else {
            return true;
        };
        self.cur_mut().code_confirm = Some(CodeConfirm {
            chat: id,
            text: text.clone(),
            kind,
            warning,
        });
        true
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
            self.cur_mut().panel =
                Panel::Help(commands::help_lines_for(self.place()));
            return;
        };
        let name = name.trim_start_matches('/');
        let line = commands::REGISTRY
            .iter()
            .position(|spec| spec.name == name)
            .map(|index| help_lines().swap_remove(index));
        match line {
            Some(line) => self.cur_mut().panel = Panel::Help(vec![line]),
            None => self.fail("Unknown command"),
        }
    }

    /// Update a live GUI query and select its earliest match.
    pub fn search_live(&mut self, view: ViewId, query: String) {
        let found = self.active_chat_of(view).and_then(|chat| {
            let hits = find(&chat.messages, &query);
            (!hits.is_empty()).then_some(Matches {
                query,
                hits,
                current: 0,
            })
        });
        if let Some(view) = self.view_mut_of(view) {
            view.search = found;
        }
    }

    fn move_search(&mut self, forward: bool) {
        let Some(search) = self.cur_mut().search.as_mut() else {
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
        self.dispatch_in(ViewId::MAIN, action)
    }

    /// A chat of a backup is only to read: the answer to an action that
    /// would change it, or none for each other action.
    fn restored_answer(
        &mut self,
        action: &Action,
    ) -> Option<Vec<Command>> {
        let chat = self.active_chat().filter(|chat| chat.restored)?;
        let returns = chat.returning.is_some();
        let id = chat.id.clone();
        match action {
            Action::Leave { confirmed } => {
                let asked = self.leave_asked.take().as_ref() == Some(&id);
                if *confirmed || asked {
                    self.action_pending = true;
                    return Some(vec![Command::DeleteHere(id)]);
                }
                self.leave_asked = Some(id);
                self.say(if returns {
                    LEAVE_RETURNING
                } else {
                    LEAVE_RESTORED
                });
            }
            Action::EditDraft(_) => {}
            Action::Send(_)
            | Action::PreviewSend(_)
            | Action::Rename(_)
            | Action::Title(_)
            | Action::SetName(_)
            | Action::Alias(..)
            | Action::AliasOf(..)
            | Action::DeleteMessage(_)
            | Action::ShowVerify(None)
            | Action::ShowMembers
            | Action::ShowRequests
            | Action::ShowInvites
            | Action::Invite
            | Action::AskAccess(_)
            | Action::OfferAccess(_) => self.fail(ONLY_TO_READ),
            _ => return None,
        }
        Some(Vec::new())
    }

    fn dispatch_current(&mut self, action: Action) -> Vec<Command> {
        if matches!(self.phase, Phase::Reading) && !reads(&action) {
            self.fail(SETUP_FIRST);
            self.hint(SETUP_HINT);
            return Vec::new();
        }
        if let Some(commands) = self.restored_answer(&action) {
            return commands;
        }
        match action {
            Action::DismissNotice => {
                self.notice = None;
                self.notice_chat = None;
            }
            Action::Unselect => self.cur_mut().clear(),
            Action::Help(name) => self.help(name),
            Action::ShowChats => {
                self.cur_mut().panel =
                    Panel::Chats { filter: String::new() };
            }
            Action::Open(name) => {
                self.open_name(&name);
                self.cur_mut().panel = Panel::None;
            }
            Action::SelectChat(id) => {
                if self.snapshot.chats.iter().any(|chat| chat.id == id) {
                    self.select(id);
                }
                self.cur_mut().panel = Panel::None;
            }
            Action::CreatePersonalInvitation {
                request,
                server,
                new,
                with_access,
            } => {
                return self.create_personal_invitation(
                    request,
                    server,
                    new,
                    with_access,
                )
            }
            Action::DismissPersonalInvitation(request) => {
                self.dismiss_personal_invitation(request);
            }
            Action::ContactOn(id, new) => {
                return self.create_direct_on(id, new, false);
            }
            Action::ContactAccessOn(id, new) => {
                return self.create_direct_on(id, new, true);
            }
            Action::Contact(new) => {
                if let Some(problem) =
                    crate::text::new_direct_problem(&new)
                {
                    self.fail(problem);
                    return Vec::new();
                }
                if self.ambiguous_creation_server() || self.no_access() {
                    return Vec::new();
                }
                self.action_pending = true;
                self.contact_on = crate::text::only_creation_server(
                    &self.snapshot.gateways,
                );
                return vec![Command::CreateContact(new)];
            }
            Action::ContactAccess(new) => {
                if let Some(problem) =
                    crate::text::new_direct_problem(&new)
                {
                    self.fail(problem);
                    return Vec::new();
                }
                if self.ambiguous_creation_server()
                    || self.no_access()
                    || self.no_invitation()
                {
                    return Vec::new();
                }
                self.action_pending = true;
                self.contact_on = crate::text::only_creation_server(
                    &self.snapshot.gateways,
                );
                return vec![Command::CreateInvitation(new)];
            }
            Action::Join(code, note) => {
                if let Some(problem) = note.as_deref().and_then(|note| {
                    crate::text::typed_problem("note", note)
                }) {
                    self.fail(problem);
                    return Vec::new();
                }
                self.action_pending = true;
                // a voucher in the code field gives access to its server;
                // it has no note.
                match preview_code(&code) {
                    Ok(CodePreview::Voucher { .. }) => {
                        return vec![Command::Redeem { code }];
                    }
                    // a one-time code admits at once; nobody reads a
                    // note, so the join waits for the code alone.
                    Ok(CodePreview::Group { at_once: true, .. })
                        if note.is_some() =>
                    {
                        self.action_pending = false;
                        self.fail(JoinProblem::NoNoteAtOnce.description());
                        return Vec::new();
                    }
                    _ => {}
                }
                return vec![Command::Import(code, note)];
            }
            Action::JoinAsk(code, note) => {
                let confirmed = self
                    .cur_mut()
                    .join_confirm
                    .take()
                    .is_some_and(|c| c.code == code && c.note == note);
                // A code that does not read joins at once: the join
                // gives its problem.
                let line = match preview_code(&code) {
                    Ok(_) if !confirmed => preview_line(&code),
                    _ => None,
                };
                let Some(mut line) = line else {
                    return self
                        .dispatch_current(Action::Join(code, note));
                };
                if let Some(note) = &note {
                    line.push_str(&format!(
                        "; your note: {}",
                        clean_text(note)
                    ));
                }
                self.cur_mut().join_confirm =
                    Some(JoinConfirm { code, note, line });
            }
            Action::ShowVerify(None) => match self.active_chat() {
                Some(chat)
                    if chat.kind == GroupKind::Direct
                        && chat.setup != Setup::Ready =>
                {
                    self.fail(VERIFY_WAITS)
                }
                Some(chat) => {
                    self.cur_mut().panel = Panel::Verify {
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
                let command = match &self.cur().panel {
                    Panel::Verify { chat, code, member } => {
                        Some(match member {
                            Some(member) => Command::VerifyMember(
                                chat.clone(),
                                member.clone(),
                                code.clone(),
                            ),
                            None => {
                                Command::Verify(chat.clone(), code.clone())
                            }
                        })
                    }
                    _ => None,
                };
                if let Some(command) = command {
                    self.action_pending = true;
                    return vec![command];
                }
            }
            Action::CreateGroupAt(key, name) => {
                let Some(id) = self
                    .snapshot
                    .gateways
                    .iter()
                    .find(|g| g.key == key)
                    .map(|g| g.id)
                else {
                    return Vec::new();
                };
                if self.group_creation_pending()
                    || !self.selected_creation_server(id, false)
                {
                    return Vec::new();
                }
                self.action_pending = true;
                self.cur_mut().group_creation_result = None;
                self.group_creation =
                    Some(GroupCreation::OpenIn(self.current));
                return vec![Command::CreateGroupAt(key, name)];
            }
            Action::CreateGroupOn(id, name) => {
                if self.group_creation_pending()
                    || !self.selected_creation_server(id, false)
                {
                    return Vec::new();
                }
                self.action_pending = true;
                self.cur_mut().group_creation_result = None;
                self.group_creation =
                    Some(GroupCreation::OpenIn(self.current));
                return vec![Command::CreateGroupOn(id, name)];
            }
            Action::CreateGroup(name) => {
                if self.group_creation_pending()
                    || self.ambiguous_creation_server()
                    || self.no_access()
                {
                    return Vec::new();
                }
                self.action_pending = true;
                self.cur_mut().group_creation_result = None;
                self.group_creation =
                    Some(GroupCreation::OpenIn(self.current));
                return vec![Command::CreateGroup(name)];
            }
            Action::Invite => {
                if self.no_chat_access() {
                    return Vec::new();
                }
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
            Action::Link { uses, days } => {
                if self.no_chat_access() {
                    return Vec::new();
                }
                return self.group_command(Rights::INVITE, |_, chat| {
                    Some(Command::CreateInvite(
                        chat.id,
                        InviteOptions {
                            kind: InviteKind::Link,
                            uses,
                            days,
                            approval: true,
                        },
                    ))
                });
            }
            Action::ShowInvites => {
                if self.active_group().is_some() {
                    self.cur_mut().panel = Panel::Invites;
                }
            }
            Action::ShowRequests => {
                if self.active_group().is_some() {
                    self.cur_mut().panel = Panel::Requests;
                }
            }
            Action::ShowMembers => {
                if self.active_group().is_some() {
                    self.cur_mut().panel = Panel::Members;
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
            Action::AskAccess(name) => {
                return self.ask_access(Who::Name(name), false);
            }
            Action::AskAccessOf(id) => {
                return self.ask_access(Who::Id(id), false);
            }
            Action::OfferAccess(name) => {
                return self.ask_access(Who::Name(name), true);
            }
            Action::OfferAccessOf(id) => {
                return self.ask_access(Who::Id(id), true);
            }
            Action::AnswerAsk(name, accept) => {
                return self.answer_ask(Some(name), None, accept);
            }
            Action::AnswerAskOf(ask, accept) => {
                return self.answer_ask(None, Some(ask), accept);
            }
            Action::CancelAsk => return self.cancel_ask(None),
            Action::CancelAskOf(ask) => return self.cancel_ask(Some(ask)),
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
            Action::ShowEnroll => self.cur_mut().panel = Panel::Enroll,
            Action::ShowDevices => self.cur_mut().panel = Panel::Devices,
            Action::StartLink => {
                if self.no_self_group() {
                    return Vec::new();
                }
                // it cannot add a device to the old chats before that
                if self.backup.words_needed {
                    self.ask_old_words();
                    return Vec::new();
                }
                self.cur_mut().link_error = None;
                self.cur_mut().panel = Panel::LinkPassword
            }
            Action::LinkPassword(password) => {
                if self.views.values().any(|view| view.link_pending) {
                    if !self.cur().link_pending {
                        self.cur_mut().link_error = Some(
                            "Device authorization is already running",
                        );
                    }
                    return Vec::new();
                }
                let view = self.current;
                self.cur_mut().link_pending = true;
                self.cur_mut().link_error = None;
                self.cur_mut().panel = Panel::Devices;
                self.action_pending = true;
                return vec![Command::LinkDevice(view, password)];
            }
            Action::JoinDevice { code, name } => {
                self.action_pending = true;
                return vec![Command::JoinDevice(code, name)];
            }
            Action::StartRemove(name) => {
                // a name of two devices names neither
                let named: Vec<_> = self
                    .snapshot
                    .devices
                    .iter()
                    .filter(|device| device.name == name && !device.this)
                    .map(|device| device.leaf.clone())
                    .collect();
                match named.as_slice() {
                    [leaf] => {
                        self.cur_mut().remove = Some(leaf.clone());
                        self.cur_mut().panel = Panel::RemovePassword;
                    }
                    [] => self.fail("No other own device has this name"),
                    _ => self.fail(
                        "Two devices have this name; remove it in Settings",
                    ),
                }
            }
            Action::StartRemoveLeaf(leaf) => {
                let known = self
                    .snapshot
                    .devices
                    .iter()
                    .any(|device| device.leaf == leaf && !device.this);
                if known {
                    self.cur_mut().remove = Some(leaf);
                    self.cur_mut().panel = Panel::RemovePassword;
                }
            }
            Action::RemovePassword(password) => {
                let Some(leaf) = self.cur_mut().remove.take() else {
                    return Vec::new();
                };
                self.cur_mut().panel = Panel::Devices;
                self.action_pending = true;
                return vec![Command::RemoveDevice(leaf, password)];
            }
            Action::ConfirmLink(accept) => {
                let waiting = self
                    .snapshot
                    .link
                    .as_ref()
                    .is_some_and(|link| link.request.is_some());
                if !waiting {
                    self.fail(NO_LINK_REQUEST);
                    return Vec::new();
                }
                self.action_pending = true;
                return vec![Command::ConfirmLink(accept)];
            }
            Action::AskHistory => return vec![Command::AskHistory],
            Action::OpenSaved => {
                self.action_pending = true;
                return vec![Command::OpenSaved];
            }
            Action::ShowBackup => self.cur_mut().panel = Panel::Backup,
            Action::ShowGuide => {
                let restored = matches!(self.phase, Phase::Reading)
                    || self.snapshot.guide.is_some();
                if restored {
                    self.cur_mut().panel = Panel::ReturnGuide;
                } else {
                    self.fail(NEW_PROFILE_ONLY);
                }
            }
            Action::StartTakeRoots => {
                if self.backup.words_needed {
                    self.ask_old_words();
                } else {
                    self.fail(crate::recovery::NOT_NEEDED);
                }
            }
            Action::TakeRoots(words) if !self.roots_pending => {
                self.roots_error = None;
                match RecoveryKey::parse(&words) {
                    Ok(key) => {
                        self.roots_pending = true;
                        return vec![Command::TakeRoots { key }];
                    }
                    // the error has the place of a word, never the word
                    Err(error) => {
                        self.roots_error = Some(error.to_string());
                        self.fail_in_sheet(error.to_string());
                    }
                }
            }
            // the worker has the words
            Action::TakeRoots(_) => {}
            Action::LostWords => {
                if self.backup.words_needed {
                    self.ask_loss();
                }
            }
            // no yes with no question
            Action::AcceptLoss => {
                if matches!(self.cur().panel, Panel::KeyLoss(_)) {
                    self.new_key(true);
                }
            }
            Action::StartRecoveryKey => {
                if let Some(name) = &self.backup.primary {
                    let name = clean_text(name);
                    self.fail(format!(
                        "Make the recovery key on {name}, your main device"
                    ));
                    return Vec::new();
                }
                if self.backup.words_needed {
                    self.ask_old_words();
                } else if self.backup.without_root > 0 {
                    self.ask_loss();
                } else {
                    self.new_key(false);
                }
            }
            Action::RecoveryWords(text) => {
                let Some(form) = self.key_form.take() else {
                    return Vec::new();
                };
                if !form.check(&text) {
                    self.key_form = Some(form);
                    self.fail_in_sheet(crate::recovery::WRONG_WORDS);
                    return Vec::new();
                }
                self.cur_mut().panel = Panel::None;
                let loss = form.loses_chats();
                self.say(crate::recovery::KEY_WORKS);
                if self.backup.folder.is_none() {
                    self.hint("/backup folder PATH");
                }
                let key = form.into_key();
                return vec![if loss {
                    Command::RecoveryKeyWithLoss(key)
                } else {
                    Command::RecoveryKey(key)
                }];
            }
            Action::BackupFolder(folder) => {
                return vec![Command::BackupFolder(folder)];
            }
            Action::BackupNow => {
                if !self.backup.key {
                    self.fail("Make a recovery key first");
                    self.hint("/backup key");
                    return Vec::new();
                }
                if self.backup.folder.is_none() {
                    self.fail("Choose a folder for the backups first");
                    self.hint("/backup folder PATH");
                    return Vec::new();
                }
                return vec![Command::BackupNow];
            }
            Action::BackupLater => return vec![Command::BackupLater],
            Action::ShareBackup(directory) => {
                if !self.backup.key {
                    self.fail("Make a recovery key first");
                    return Vec::new();
                }
                self.backup_file = BackupFile::Writing;
                return vec![Command::ShareBackup(directory)];
            }
            Action::BackupSent(sent) => {
                self.backup_file = BackupFile::None;
                return vec![Command::BackupSent(sent)];
            }
            Action::Restore { file, words } => {
                if !matches!(self.phase, Phase::NeedsSetup) {
                    self.fail(NEW_PROFILE_ONLY);
                    return Vec::new();
                }
                return match RecoveryKey::parse(&words) {
                    Ok(key) => {
                        self.restoring = true;
                        vec![Command::Restore { file, key }]
                    }
                    // the error has the place of a word, never the word
                    Err(error) => {
                        self.fail(error.to_string());
                        Vec::new()
                    }
                };
            }
            Action::ShowSetup => match self.phase {
                Phase::Reading => {
                    self.phase = Phase::NeedsSetup;
                    self.cur_mut().panel = Panel::None;
                }
                _ => self.fail("This profile has a server"),
            },
            Action::ReadRestored => {
                if matches!(self.phase, Phase::NeedsSetup)
                    && !self.snapshot.chats.is_empty()
                {
                    self.phase = Phase::Reading;
                }
            }
            Action::EnrollCode(code) => {
                if code.connection.endpoint != self.snapshot.server {
                    self.fail("This server code is for another server");
                    return Vec::new();
                }
                self.cur_mut().panel = Panel::None;
                self.action_pending = true;
                return vec![Command::Enroll(code.enrollment)];
            }
            Action::Enroll(token) => {
                self.cur_mut().panel = Panel::None;
                self.action_pending = true;
                return vec![Command::Enroll(token)];
            }
            // a direct chat is deleted with its history, so a typed
            // command asks once; the GUI asks in its own sheet.
            Action::Leave { confirmed } => {
                match self.active_chat().cloned() {
                    Some(chat) if chat.kind == GroupKind::Direct => {
                        let asked = self.leave_asked.take()
                            == Some(chat.id.clone());
                        if !confirmed && !asked {
                            self.leave_asked = Some(chat.id);
                            let note = crate::onboard::all_devices_note(
                                &self.snapshot.devices,
                            );
                            self.say(format!(
                                "/leave again deletes this chat and its \
                                 history; the other person sees that you \
                                 left.{note}"
                            ));
                            return Vec::new();
                        }
                        if self.leaving.insert(chat.id.clone()) {
                            self.action_pending = true;
                            return vec![Command::Leave(chat.id)];
                        }
                        return Vec::new();
                    }
                    _ => {
                        return self.group_command(0, |state, chat| {
                            state
                                .leaving
                                .insert(chat.id.clone())
                                .then_some(Command::Leave(chat.id))
                        });
                    }
                }
            }
            Action::DeleteHere => {
                let Some(chat) = self.cur().active.clone() else {
                    self.fail(SELECT_FIRST);
                    return Vec::new();
                };
                self.delete_here = None;
                self.action_pending = true;
                return vec![Command::DeleteHere(chat)];
            }
            Action::DeleteHereOf(chat) => {
                self.delete_here = None;
                self.action_pending = true;
                return vec![Command::DeleteHere(chat)];
            }
            Action::CancelDeleteHere => self.delete_here = None,
            Action::Rename(name) => match self.cur().active.clone() {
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
                        self.cur_mut().search = None;
                        self.fail("No matches");
                    } else {
                        let current = hits.len() - 1;
                        self.cur_mut().search =
                            Some(Matches { query, hits, current });
                    }
                }
                None => self.fail(SELECT_FIRST),
            },
            Action::SearchNext => self.move_search(true),
            Action::SearchPrevious => self.move_search(false),
            Action::ClosePanel => {
                self.cur_mut().code_confirm = None;
                self.cur_mut().join_confirm = None;
                if matches!(self.cur().panel, Panel::None) {
                    self.cur_mut().search = None;
                }
                self.cur_mut().panel = Panel::None;
            }
            Action::Status => self.cur_mut().panel = Panel::Status,
            Action::Debug => {
                if self.debug.is_some() {
                    self.cur_mut().panel = Panel::Debug;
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
            Action::Send(text) => return self.send(text, false),
            Action::PreviewSend(text) => return self.send(text, true),
            Action::CancelCodeSend => {
                self.cur_mut().code_confirm = None;
                self.cur_mut().join_confirm = None;
            }
            Action::ShowSettings => {
                let lines =
                    commands::setting_lines(self.snapshot.code_warning);
                self.cur_mut().panel = Panel::Help(lines);
            }
            Action::SetCodeWarning(on) => {
                return vec![Command::SetCodeWarning(on)];
            }
            Action::ShowTor => {
                let lines = commands::tor_lines(&self.tor, &self.bridges);
                self.cur_mut().panel = Panel::Help(lines);
            }
            Action::SetBridges(bridges) => {
                return vec![Command::SetBridges(bridges)];
            }
            Action::DropSnowflake => match &self.bridges {
                Bridges::Snowflake => {
                    return vec![Command::SetBridges(Bridges::Off)];
                }
                Bridges::Off => self.say("No Snowflake is set"),
                Bridges::Lines(_) => self.say(
                    "No Snowflake is set: own bridge lines are in use; \
                     /tor no-bridges drops them",
                ),
            },
            Action::TorStaysOn => self.fail(
                "Tor cannot be turned off: an onion server needs it; \
                 /tor no-bridges uses no bridge",
            ),
            Action::AddBridge(line) => {
                let mut lines = match &self.bridges {
                    Bridges::Lines(lines) => lines.clone(),
                    _ => Vec::new(),
                };
                lines.push(line);
                return vec![Command::SetBridges(Bridges::Lines(lines))];
            }
            Action::RememberGroupServer(id) => {
                if !matches!(self.phase, Phase::Open)
                    || !self
                        .snapshot
                        .gateways
                        .iter()
                        .any(|g| g.key == id && g.can_create)
                {
                    return Vec::new();
                }
                self.last_group_server = Some(id);
                return vec![Command::RememberGroupServer(id)];
            }
            Action::RemoveServer(id) => {
                if !matches!(self.phase, Phase::Open)
                    || self.action_pending
                    || !self
                        .snapshot
                        .gateways
                        .iter()
                        .any(|g| g.key == id && g.remove_problem.is_none())
                {
                    return Vec::new();
                }
                self.action_pending = true;
                return vec![Command::RemoveServer(id)];
            }
            Action::SetServerAlias(id, name) => {
                if !self.snapshot.gateways.iter().any(|g| g.key == id) {
                    return Vec::new();
                }
                self.action_pending = true;
                return vec![Command::SetServerAlias(id, name)];
            }
            Action::LoadAppearance => {
                return vec![Command::LoadAppearance]
            }
            Action::SetAppearance(chat, field, color) => {
                if !matches!(self.phase, Phase::Open) {
                    return Vec::new();
                }
                self.appearance.set(chat.as_deref(), field, color);
                self.pending_appearance.push_back((
                    chat.clone(),
                    field,
                    color,
                ));
                return vec![Command::SetAppearance(chat, field, color)];
            }
            Action::EditDraft(text) => self.edit_draft(text),
            Action::MarkRead => {
                let chat = self.active_chat();
                let unread = chat.is_some_and(|chat| chat.unread > 0);
                let visible =
                    self.current != ViewId::MAIN || self.main_chat_visible;
                if visible
                    && self.cur().at_bottom
                    && unread
                    && !self.cur().read_pending
                {
                    if let Some(id) = self.cur().active.clone() {
                        self.cur_mut().read_pending = true;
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
