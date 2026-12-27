//! Bounded native Settings presentation and input decoding.
use super::{
    AuthorizationKind, BackupStep, LinkConfirmation, SettingsFlow,
    SettingsReply, SettingsRequest,
};
use crate::{
    recovery,
    session::Session,
    state::{BackupFile, Panel},
    text::clean_text,
};
use im_core::{
    client::{Bridges, Problem, ServerKey},
    group::MemberId,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
};
use zeroize::Zeroizing;

pub const MAX_REQUEST: usize = 64 * 1024;
pub const MAX_SNAPSHOT: usize = 256 * 1024;
const PAGE: usize = 64;

#[derive(Default)]
pub struct UiContext {
    pub version: String,
    pub theme: u32,
    pub palette: Vec<(String, u32)>,
    pub tor_hint: String,
    pub notifications: bool,
    pub biometrics: bool,
    pub biometric_pending: bool,
    pub biometric_error: Option<String>,
    pub initial_devices: bool,
    pub initial_connection: bool,
    pub initial_backup: bool,
    pub preference_pending: bool,
    pub preference_error: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    SelectServer {
        key: ServerKey,
    },
    Reconnect {
        key: ServerKey,
    },
    ServerAlias {
        key: ServerKey,
        alias: Option<String>,
    },
    Theme {
        choice: u32,
    },
    CodeWarning {
        on: bool,
    },
    Bridges {
        mode: String,
    },
    AddBridge {
        line: String,
    },
    Background {
        color: Option<u32>,
    },
    HistoryRetry,
    BackupKey,
    BackupWritten,
    BackupOld,
    BackupLost,
    BackupAcceptLoss,
    BackupCancel,
    BackupShare {
        directory: String,
    },
    BackupSent {
        sent: bool,
    },
    BeginLink,
    BeginRemove {
        leaf: MemberId,
    },
    CancelAuthorization,
    ConfirmLink {
        name: String,
        sas: String,
        expires_at: u64,
        accept: bool,
    },
    Page {
        collection: String,
        cursor: String,
    },
}

/// Platform preferences use a separate serial writer, not the core worker.
pub fn theme_request(bytes: &[u8]) -> Result<Option<u32>, &'static str> {
    if bytes.len() > MAX_REQUEST {
        return Err("Settings request is too large");
    }
    let input: Input = serde_json::from_slice(bytes)
        .map_err(|_| "Invalid settings request")?;
    match input {
        Input::Theme { choice } if choice <= 2 => Ok(Some(choice)),
        Input::Theme { .. } => Err("Invalid theme choice"),
        _ => Ok(None),
    }
}

/// No partial writes, including between the size and copy calls.
pub fn copy_snapshot(bytes: &[u8], output: &mut [u8]) -> usize {
    if output.len() >= bytes.len() {
        output[..bytes.len()].copy_from_slice(bytes);
    }
    bytes.len()
}

pub struct SettingsPresentation {
    pub flow: SettingsFlow,
    authorization: Option<(u64, AuthorizationKind)>,
    pub last_request: u64,
    error: Option<&'static str>,
    selected_server: Option<ServerKey>,
    servers: usize,
    transfers: usize,
    shown_revisions: Option<(u64, u64)>,
}

fn server_json(g: &super::SettingsServer) -> Value {
    json!({
        "key": g.key, "label": g.label, "status": g.status,
        "endpoint": g.endpoint, "alias": g.alias,
        "registered": g.registered, "chat_tokens": g.chat_tokens,
        "connected": g.connected, "connecting": g.connecting,
        "route": if g.via_tor { "Tor" } else { "Direct" },
        "client_protocol": im_wire::PROTOCOL_VERSION,
        "transport": "TLS"
    })
}

/// The guide of a restore, in a profile that a restore made.
fn guide_json(session: &Session) -> Value {
    if session.state.snapshot.guide.is_none() {
        return Value::Null;
    }
    let guide = session.state.guide();
    json!({ "title": guide.title, "lines": guide.lines })
}

/// The page "Backup". The words have their own call.
fn backup_json(flow: &SettingsFlow, session: &Session, now: u64) -> Value {
    let view = &session.state.backup;
    let (file, failed) = match &session.state.backup_file {
        BackupFile::Ready(path) => (path.to_str(), None),
        BackupFile::Failed(text) => (None, Some(*text)),
        BackupFile::None | BackupFile::Writing => (None, None),
    };
    let (panel, loss) = match flow.panel(session) {
        Some(Panel::OldWords) => (Some("words"), None),
        Some(Panel::KeyLoss(loss)) => {
            (Some("loss"), Some(recovery::loss_text(*loss)))
        }
        Some(Panel::RecoveryKey) => (Some("key"), None),
        _ => (None, None),
    };
    json!({
        "panel": panel,
        "loss_text": loss,
        "loss_action": recovery::LOSE_CHATS,
        "words_text": view.words_needed.then_some(recovery::WORDS_NEEDED),
        "words_action": recovery::TYPE_WORDS,
        "words_title": recovery::OLD_WORDS_TITLE,
        "words_lost": recovery::WORDS_LOST,
        "roots_error": session.state.roots_error,
        "roots_pending": session.state.roots_pending,
        "write_down": recovery::WRITE_DOWN,
        "notes": recovery::notes(view),
        "key": view.key,
        "key_text": recovery::key_text(view),
        "last_text": recovery::last_text(view.last, now),
        "can_make": view.primary.is_none(),
        "asked": flow.recovery_asked(session),
        "writing": session.state.backup_file == BackupFile::Writing,
        "file": file,
        "failed": failed,
    })
}

fn revision<T: Hash>(items: T) -> u64 {
    let mut hash = DefaultHasher::new();
    items.hash(&mut hash);
    hash.finish()
}
fn cursor(
    token: u64,
    revision: u64,
    offset: usize,
    count: usize,
) -> Value {
    if offset < count {
        json!(format!("{token}:{revision}:{offset}"))
    } else {
        Value::Null
    }
}

impl SettingsPresentation {
    pub fn open(session: &mut Session) -> Option<Self> {
        Some(Self {
            flow: SettingsFlow::open(session)?,
            authorization: None,
            last_request: 0,
            error: None,
            selected_server: None,
            servers: 0,
            transfers: 0,
            shown_revisions: None,
        })
    }
    pub fn begin_preference(&mut self) -> u64 {
        self.error = None;
        self.last_request = super::token();
        self.last_request
    }
    pub fn token(&self) -> u64 {
        self.flow.token()
    }
    fn revisions(&self, session: &Session) -> (u64, u64) {
        let snapshot = &session.state.snapshot;
        (
            revision((
                "servers",
                snapshot
                    .gateways
                    .iter()
                    .map(|g| g.key)
                    .collect::<Vec<_>>(),
            )),
            revision((
                "transfers",
                snapshot
                    .transfers
                    .iter()
                    .map(|t| (&t.chat, &t.device))
                    .collect::<Vec<_>>(),
            )),
        )
    }
    fn reply(&mut self, reply: SettingsReply) -> bool {
        match reply {
            SettingsReply::Rejected(reason) => {
                self.error = Some(reason);
                false
            }
            SettingsReply::Accepted(request) => {
                self.error = None;
                self.last_request = request;
                true
            }
            SettingsReply::Authorization { request, kind } => {
                self.error = None;
                self.last_request = 0;
                self.authorization = Some((request, kind));
                true
            }
        }
    }
    pub fn request(
        &mut self,
        session: &mut Session,
        bytes: &[u8],
    ) -> bool {
        if self.flow.snapshot(session, 0).is_none() {
            return false;
        }
        if bytes.len() > MAX_REQUEST {
            self.error = Some("Settings request is too large");
            return false;
        }
        let Ok(input) = serde_json::from_slice::<Input>(bytes) else {
            self.error = Some("Invalid settings request");
            return false;
        };
        let request = match input {
            Input::SelectServer { key } => {
                if !self.flow.has_server(session, key) {
                    self.error = Some("Server is missing");
                    return false;
                }
                self.selected_server = Some(key);
                self.error = None;
                return true;
            }
            Input::BackupKey => {
                return self.backup(session, BackupStep::Start)
            }
            Input::BackupWritten => {
                return self.backup(session, BackupStep::Written)
            }
            Input::BackupOld => {
                return self.backup(session, BackupStep::OldWords)
            }
            Input::BackupLost => {
                return self.backup(session, BackupStep::Lost)
            }
            Input::BackupAcceptLoss => {
                return self.backup(session, BackupStep::AcceptLoss)
            }
            Input::BackupCancel => {
                return self.backup(session, BackupStep::Cancel)
            }
            Input::BackupShare { directory } => {
                let step = BackupStep::Share(directory.into());
                return self.backup(session, step);
            }
            Input::BackupSent { sent } => {
                return self.backup(session, BackupStep::Sent(sent))
            }
            Input::Theme { .. } => {
                self.error = Some("Invalid native theme request");
                return false;
            }
            Input::Reconnect { key } => SettingsRequest::Reconnect(key),
            Input::ServerAlias { key, alias } => {
                SettingsRequest::ServerAlias(key, alias)
            }
            Input::CodeWarning { on } => SettingsRequest::CodeWarning(on),
            Input::Bridges { mode } => match mode.as_str() {
                "off" => SettingsRequest::Bridges(Bridges::Off),
                "snowflake" => {
                    SettingsRequest::Bridges(Bridges::Snowflake)
                }
                _ => {
                    self.error = Some("Invalid bridge choice");
                    return false;
                }
            },
            Input::AddBridge { line } => SettingsRequest::AddBridge(line),
            Input::Background { color } => {
                SettingsRequest::Background(color)
            }
            Input::HistoryRetry => SettingsRequest::AskHistory,
            Input::BeginLink => SettingsRequest::BeginLink,
            Input::BeginRemove { leaf } => {
                SettingsRequest::BeginRemove(leaf)
            }
            Input::CancelAuthorization => {
                self.authorization = None;
                SettingsRequest::CancelAuthorization
            }
            Input::ConfirmLink { name, sas, expires_at, accept } => {
                SettingsRequest::ConfirmLink {
                    expected: LinkConfirmation { name, sas, expires_at },
                    accept,
                }
            }
            Input::Page { collection, cursor: value } => {
                let (servers_revision, transfers_revision) =
                    self.revisions(session);
                let (expected, count, current) = match collection.as_str()
                {
                    "servers" => (
                        servers_revision,
                        session.state.snapshot.gateways.len(),
                        &mut self.servers,
                    ),
                    "transfers" => (
                        transfers_revision,
                        session.state.snapshot.transfers.len(),
                        &mut self.transfers,
                    ),
                    _ => return false,
                };
                let parts: Vec<_> = value.split(':').collect();
                if parts.len() != 3
                    || parts[0].parse::<u64>().ok()
                        != Some(self.flow.token())
                    || parts[1].parse::<u64>().ok() != Some(expected)
                {
                    self.error =
                        Some("The settings list changed; open it again");
                    return false;
                }
                let Ok(offset) = parts[2].parse::<usize>() else {
                    return false;
                };
                if !offset.is_multiple_of(PAGE)
                    || (offset != 0 && offset >= count)
                {
                    return false;
                }
                *current = offset;
                self.error = None;
                return true;
            }
        };
        let reply = self.flow.dispatch(session, request);
        self.reply(reply)
    }
    fn backup(&mut self, session: &mut Session, step: BackupStep) -> bool {
        self.error = None;
        self.flow.backup(session, step);
        true
    }
    /// The three asked words. False when they are wrong.
    pub fn recovery_check(
        &mut self,
        session: &mut Session,
        words: Zeroizing<String>,
    ) -> bool {
        self.backup(session, BackupStep::Check(words));
        let right = self.flow.recovery_asked(session).is_none();
        if !right {
            self.error = Some(recovery::WRONG_WORDS);
        }
        right
    }
    /// The words of the lost primary, from the native field. True when
    /// the worker has them.
    pub fn old_words(
        &mut self,
        session: &mut Session,
        input: &[u8],
    ) -> bool {
        if input.len() > MAX_REQUEST {
            return false;
        }
        let Ok(text) = std::str::from_utf8(input) else {
            return false;
        };
        let words = Zeroizing::new(text.to_owned());
        self.backup(session, BackupStep::TakeRoots(words));
        session.state.roots_pending
    }
    pub fn password(
        &mut self,
        session: &mut Session,
        request: u64,
        password: Zeroizing<String>,
    ) -> bool {
        let reply = self.flow.dispatch(
            session,
            SettingsRequest::Password { request, password },
        );
        self.reply(reply)
    }
    pub fn join(
        &mut self,
        session: &mut Session,
        code: Zeroizing<String>,
        name: String,
    ) -> bool {
        let reply = self
            .flow
            .dispatch(session, SettingsRequest::Join { code, name });
        self.reply(reply)
    }
    pub fn prepare_biometrics(
        &mut self,
        session: &Session,
        request: u64,
    ) -> bool {
        if !self.flow.live(session)
            || !self.authorization.as_ref().is_some_and(
                |(current, kind)| {
                    *current == request
                        && matches!(kind, AuthorizationKind::Link)
                },
            )
            || super::link_problem(session).is_some()
        {
            return false;
        }
        self.flow.visible_result = None;
        self.error = None;
        true
    }

    pub fn authorization(&self) -> Option<(u64, AuthorizationKind)> {
        self.authorization.clone()
    }
    pub fn snapshot(
        &mut self,
        session: &Session,
        now: u64,
        ui: &UiContext,
    ) -> Option<Vec<u8>> {
        let shot = self.flow.snapshot(session, now)?;
        let (server_revision, transfer_revision) = self.revisions(session);
        if let Some((old_servers, old_transfers)) = self.shown_revisions {
            if old_servers != server_revision {
                self.servers = 0;
            }
            if old_transfers != transfer_revision {
                self.transfers = 0;
            }
        }
        self.shown_revisions = Some((server_revision, transfer_revision));
        if self.servers >= shot.servers.len() {
            self.servers = 0;
        }
        if self.transfers >= shot.transfers.len() {
            self.transfers = 0;
        }
        let authorization = self.authorization.as_ref().map(
            |(request, kind)| match kind {
                AuthorizationKind::Link => json!({
                    "request": request, "kind": "link"
                }),
                AuthorizationKind::Remove(leaf) => json!({
                    "request": request, "kind": "remove", "leaf": leaf
                }),
            },
        );
        let servers: Vec<_> = shot
            .servers
            .iter()
            .skip(self.servers)
            .take(PAGE)
            .map(server_json)
            .collect();
        let transfers: Vec<_> = shot
            .transfers
            .iter()
            .skip(self.transfers)
            .take(PAGE)
            .map(|t| {
                json!({
                    "chat": t.chat, "label": t.label,
                    "status": t.status,
                    "device": t.device, "device_name": t.device_name
                })
            })
            .collect();
        let devices: Vec<_> = shot
            .devices
            .iter()
            .map(|d| {
                json!({
                    "leaf": d.leaf,
                    "name": clean_text(&d.name),
                    "this": d.this,
                    "primary": d.primary,
                    "added_at": d.added_at
                })
            })
            .collect();
        let confirmation = shot.confirmation.map(|c| {
            json!({
                "name": c.name,
                "display_name": clean_text(&c.name),
                "sas": c.sas,
                "expires_at": c.expires_at
            })
        });
        let palette: Vec<_> = ui
            .palette
            .iter()
            .map(|(name, color)| json!({"name":name, "color":color}))
            .collect();
        let bridge_mode = match shot.bridges {
            Bridges::Off => "off",
            Bridges::Snowflake => "snowflake",
            Bridges::Lines(_) => "lines",
        };
        let error = self
            .error
            .map(str::to_owned)
            .or_else(|| shot.error.map(str::to_owned))
            .or_else(|| ui.biometric_error.clone())
            .or_else(|| ui.preference_error.clone());
        let previous_servers = self
            .servers
            .checked_sub(PAGE)
            .map(|offset| {
                cursor(
                    self.token(),
                    server_revision,
                    offset,
                    shot.servers.len(),
                )
            })
            .unwrap_or(Value::Null);
        let previous_transfers = self
            .transfers
            .checked_sub(PAGE)
            .map(|offset| {
                cursor(
                    self.token(),
                    transfer_revision,
                    offset,
                    shot.transfers.len(),
                )
            })
            .unwrap_or(Value::Null);
        let next_servers = cursor(
            self.token(),
            server_revision,
            self.servers + PAGE,
            shot.servers.len(),
        );
        let next_transfers = cursor(
            self.token(),
            transfer_revision,
            self.transfers + PAGE,
            shot.transfers.len(),
        );
        let mut value = json!({
            "version": ui.version,
            "theme": ui.theme,
            "palette": palette,
            "tor_hint": ui.tor_hint,
            "notifications": ui.notifications,
            "biometrics": ui.biometrics,
            "biometric_pending": ui.biometric_pending,
            "initial_devices": ui.initial_devices,
            "initial_connection": ui.initial_connection,
            "initial_backup": ui.initial_backup,
            "preference_pending": ui.preference_pending,
            "connection": shot.connection,
            "tor": shot.tor,
            "bridge_mode": bridge_mode,
            "code_warning": shot.code_warning,
            "background": shot.background,
            "servers": servers,
            "selected_server": shot.servers.iter()
                .find(|g| Some(g.key) == self.selected_server)
                .map(server_json),
            "devices": devices,
            "transfers": transfers,
            "history": shot.history,
            "history_details": shot.history_details,
            "retry_history": shot.retry_history,
            "link_problem": shot.link_problem,
            "can_join": shot.can_join,
            "busy": shot.busy,
            "request": shot.request,
            "submitted_request": self.last_request,
            "authorization": authorization,
            "has_code": shot.has_code,
            "confirmation": confirmation,
            "sas": shot.sas,
            "expires_at": shot.expires_at,
            "expires_minutes": shot.expires_at.map(|expiry| {
                expiry.saturating_sub(now).div_ceil(60)
            }),
            "backup": backup_json(&self.flow, session, now),
            "error": error,
            "next_servers": next_servers,
            "previous_servers": previous_servers,
            "next_transfers": next_transfers,
            "previous_transfers": previous_transfers
        });
        let snapshot = &session.state.snapshot;
        let replaced = Problem::Replaced.description();
        value["returning"] = json!(snapshot.returning);
        value["return_text"] = json!(recovery::return_status(snapshot));
        value["replaced"] = json!(snapshot.replaced);
        value["replaced_text"] =
            json!(snapshot.replaced.then_some(replaced));
        value["guide"] = guide_json(session);
        let bytes = serde_json::to_vec(&value).ok()?;
        Some(if bytes.len() > MAX_SNAPSHOT {
            serde_json::to_vec(&json!({
                "overflow": true,
                "error": "Settings data is too large. Try another page."
            }))
            .ok()?
        } else {
            bytes
        })
    }
    pub fn close(self, session: &mut Session) {
        self.flow.close(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_settings::tests::session;
    use im_core::client::{GatewayView, ServerKey};
    use serde_json::{json, Value};

    fn server(n: u32) -> GatewayView {
        let mut key = [0; 32];
        key[..4].copy_from_slice(&n.to_le_bytes());
        GatewayView {
            confirmed: true,
            key: ServerKey(key),
            remove_problem: None,
            alias: None,
            id: n,
            name: format!("Server {n}"),
            endpoint: String::new(),
            registered: true,
            can_create: true,
            chat_tokens: 0,
            problem: None,
            halted: None,
            halted_chat: None,
            invite_balance: None,
            invite_delayed: false,
            self_group: false,
        }
    }

    #[test]
    fn settings_biometrics_rejects_a_dismissed_or_replaced_form() {
        let (mut session, commands, _events) = session();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        assert!(ui.request(&mut session, br#"{"op":"begin_link"}"#));
        let (old, _) = ui.authorization().unwrap();
        assert!(ui.prepare_biometrics(&session, old));
        ui.request(&mut session, br#"{"op":"cancel_authorization"}"#);
        assert!(!ui.prepare_biometrics(&session, old));
        assert!(!ui.password(
            &mut session,
            old,
            "saved password".to_owned().into()
        ));
        assert!(ui.request(&mut session, br#"{"op":"begin_link"}"#));
        assert_ne!(ui.authorization().unwrap().0, old);
        assert!(!ui.prepare_biometrics(&session, old));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn settings_codec_rejects_malformed_and_secret_json_input() {
        let (mut session, _commands, _events) = session();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        for bytes in [
            &b"not json"[..],
            &b"\xff"[..],
            &b"{\"op\":\"password\",\"password\":\"secret\"}"[..],
            &vec![b'x'; 65537][..],
        ] {
            assert!(!ui.request(&mut session, bytes));
            assert!(!ui.flow.snapshot(&session, 0).unwrap().busy);
        }
    }

    #[test]
    fn settings_codec_accepts_only_three_platform_theme_choices() {
        for choice in 0..=2 {
            let bytes = serde_json::to_vec(
                &json!({"op":"theme", "choice":choice}),
            )
            .unwrap();
            assert_eq!(theme_request(&bytes).unwrap(), Some(choice));
        }
        assert!(theme_request(br#"{"op":"theme","choice":3}"#).is_err());
        assert!(theme_request(&vec![b'x'; 65537]).is_err());
        assert_eq!(
            theme_request(br#"{"op":"history_retry"}"#).unwrap(),
            None
        );
    }

    #[test]
    fn settings_codec_does_not_write_a_partial_snapshot() {
        let mut output = [9u8; 2];
        assert_eq!(copy_snapshot(b"hello", &mut output), 5);
        assert_eq!(output, [9, 9]);
        let mut output = [0u8; 5];
        assert_eq!(copy_snapshot(b"hello", &mut output), 5);
        assert_eq!(&output, b"hello");
    }

    #[test]
    fn settings_codec_pages_all_servers_and_rejects_foreign_cursors() {
        let (mut session, _commands, _events) = session();
        session.state.snapshot.gateways = (0..65).map(server).collect();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let first: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &UiContext::default()).unwrap(),
        )
        .unwrap();
        assert_eq!(first["servers"].as_array().unwrap().len(), 64);
        let cursor = first["next_servers"].as_str().unwrap();
        let action = serde_json::to_vec(
            &json!({"op":"page", "collection":"servers", "cursor":cursor}),
        )
        .unwrap();
        assert!(ui.request(&mut session, &action));
        let second: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &UiContext::default()).unwrap(),
        )
        .unwrap();
        assert_eq!(second["servers"].as_array().unwrap().len(), 1);
        assert_eq!(second["servers"][0]["label"], "Server 64");
        let mut other = SettingsPresentation::open(&mut session).unwrap();
        assert!(!other.request(&mut session, &action));
        ui.close(&mut session);
        session.state.apply(crate::worker::Event::Locked);
        assert!(other
            .snapshot(&session, 0, &UiContext::default())
            .is_none());
    }

    #[test]
    fn settings_codec_resets_a_page_when_its_sources_change() {
        let (mut session, _commands, _events) = session();
        session.state.snapshot.gateways = (0..65).map(server).collect();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let first: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &UiContext::default()).unwrap(),
        )
        .unwrap();
        let action = serde_json::to_vec(&json!({
            "op":"page", "collection":"servers",
            "cursor":first["next_servers"]
        }))
        .unwrap();
        assert!(ui.request(&mut session, &action));
        session.state.snapshot.gateways.insert(0, server(99));
        let changed: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &UiContext::default()).unwrap(),
        )
        .unwrap();
        assert_eq!(changed["servers"][0]["label"], "Server 99");
        assert!(!ui.request(&mut session, &action));
    }

    #[test]
    fn settings_server_details_follow_the_key_across_pages() {
        let (mut session, commands, _events) = session();
        session.state.snapshot.gateways = (0..65).map(server).collect();
        let chosen = server(64).key;
        session.state.snapshot.gateways[64].endpoint =
            "example.onion:443".into();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let select = serde_json::to_vec(&json!({
            "op":"select_server", "key":chosen
        }))
        .unwrap();
        assert!(ui.request(&mut session, &select));
        let page: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &UiContext::default()).unwrap(),
        )
        .unwrap();
        assert!(page["servers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| g["key"] != json!(chosen)));
        assert_eq!(page["selected_server"]["key"], json!(chosen));
        session.state.snapshot.gateways.reverse();
        let shot: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &UiContext::default()).unwrap(),
        )
        .unwrap();
        assert_eq!(shot["selected_server"]["key"], json!(chosen));
        assert_eq!(shot["selected_server"]["label"], "Server 64");
        assert_eq!(shot["selected_server"]["route"], "Tor");
        assert_eq!(
            shot["selected_server"]["client_protocol"],
            im_wire::PROTOCOL_VERSION
        );
        assert!(commands.try_recv().is_err());
        session.state.snapshot.gateways[0] = server(99);
        let shot: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &UiContext::default()).unwrap(),
        )
        .unwrap();
        assert!(shot["selected_server"].is_null());
        for op in ["select_server", "reconnect", "server_alias"] {
            let request = serde_json::to_vec(&json!({
                "op":op, "key":chosen
            }))
            .unwrap();
            assert!(!ui.request(&mut session, &request));
        }
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn settings_server_actions_keep_the_selected_identity() {
        let (mut session, commands, events) = session();
        let chosen = server(1).key;
        session.state.snapshot.gateways = vec![server(1), server(2)];
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let request = serde_json::to_vec(&json!({
            "op":"reconnect", "key":chosen
        }))
        .unwrap();
        assert!(ui.request(&mut session, &request));
        let crate::worker::Command::NativeSettings {
            view,
            request,
            operation,
        } = commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        assert!(matches!(operation,
            super::super::SettingsOperation::Reconnect(key)
                if key == chosen));
        events
            .send(crate::worker::Event::NativeSettings {
                view,
                request,
                result: Err("offline"),
            })
            .unwrap();
        session.tick();
        let rename = serde_json::to_vec(&json!({
            "op":"server_alias", "key":chosen, "alias":"  Friends  "
        }))
        .unwrap();
        assert!(ui.request(&mut session, &rename));
        let crate::worker::Command::NativeSettings { operation, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        assert!(matches!(operation,
            super::super::SettingsOperation::ServerAlias(key, Some(name))
                if key == chosen && name == "Friends"));
    }

    #[test]
    fn settings_codec_keeps_connection_entry_distinct_from_devices() {
        let (mut session, _commands, _events) = session();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let context =
            UiContext { initial_connection: true, ..Default::default() };
        let shot: Value = serde_json::from_slice(
            &ui.snapshot(&session, 0, &context).unwrap(),
        )
        .unwrap();
        assert_eq!(shot["initial_connection"], true);
        assert_eq!(shot["initial_devices"], false);
    }

    #[test]
    fn settings_codec_reports_snapshot_overflow_without_private_data() {
        let (mut session, _commands, _events) = session();
        let mut gateway = server(1);
        gateway.name = "x".repeat(270000);
        session.state.snapshot.gateways.push(gateway);
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let bytes =
            ui.snapshot(&session, 0, &UiContext::default()).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["overflow"], true);
        assert!(bytes.len() < 1024);
    }

    fn page(ui: &mut SettingsPresentation, session: &Session) -> Value {
        let bytes = ui.snapshot(session, 0, &UiContext::default());
        serde_json::from_slice(&bytes.unwrap()).unwrap()
    }

    #[test]
    fn the_snapshot_carries_the_return_and_its_guide() {
        let (mut session, _commands, _events) = session();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let none = page(&mut ui, &session);
        assert_eq!(none["returning"], 0);
        assert_eq!(none["replaced"], false);
        for text in ["return_text", "replaced_text", "guide"] {
            assert!(none[text].is_null(), "{text}");
        }
        let snapshot = &mut session.state.snapshot;
        snapshot.returning = 2;
        snapshot.replaced = true;
        snapshot.guide = Some(false);
        let back = page(&mut ui, &session);
        assert_eq!(back["returning"], 2);
        assert_eq!(back["return_text"], "Coming back to 2 chats");
        assert_eq!(back["replaced"], true);
        assert_eq!(
            back["replaced_text"],
            im_core::client::Problem::Replaced.description()
        );
        let guide = recovery::RETURN_GUIDE;
        assert_eq!(back["guide"]["title"], guide.title);
        assert_eq!(back["guide"]["lines"], json!(guide.lines));
    }

    #[test]
    fn the_backup_page_has_the_shared_notes() {
        let (mut session, _commands, _events) = session();
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let notes = |ui: &mut _, session: &_| {
            page(ui, session)["backup"]["notes"].clone()
        };
        let limits = recovery::LIMITS;
        assert_eq!(notes(&mut ui, &session), json!([limits]));
        session.state.backup.destroy_old = true;
        assert_eq!(
            notes(&mut ui, &session),
            json!([recovery::DESTROY_OLD, limits])
        );
        session.state.backup.keep_old = true;
        assert_eq!(
            notes(&mut ui, &session),
            json!([recovery::KEEP_OLD, limits])
        );
        session.state.backup.renew = true;
        assert_eq!(
            notes(&mut ui, &session),
            json!([recovery::RENEW, recovery::KEEP_OLD, limits])
        );
        let page = page(&mut ui, &session);
        assert_eq!(page["backup"]["write_down"], recovery::WRITE_DOWN);
    }

    #[test]
    fn the_backup_page_takes_the_old_words() {
        let (mut session, commands, events) = session();
        session.state.backup.key = true;
        session.state.backup.words_needed = true;
        session.state.backup.without_root = 3;
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let shown = page(&mut ui, &session);
        assert_eq!(shown["backup"]["words_text"], recovery::WORDS_NEEDED);
        assert_eq!(shown["link_problem"], recovery::WORDS_NEEDED);
        assert!(shown["backup"]["panel"].is_null());
        // both the request and a new key open the form of the words
        for op in ["backup_old", "backup_key"] {
            let request = json!({ "op": op }).to_string();
            assert!(ui.request(&mut session, request.as_bytes()));
            let shown = page(&mut ui, &session);
            assert_eq!(shown["backup"]["panel"], "words", "{op}");
            assert!(shown["backup"]["asked"].is_null());
            let cancel = br#"{"op":"backup_cancel"}"#;
            assert!(ui.request(&mut session, cancel));
            assert!(page(&mut ui, &session)["backup"]["panel"].is_null());
        }
        ui.request(&mut session, br#"{"op":"backup_old"}"#);
        // bytes that are no text, and too many of them, change nothing
        for bad in [&b"\xff\xfe"[..], &vec![b'a'; MAX_REQUEST + 1]] {
            assert!(!ui.old_words(&mut session, bad));
            let shown = page(&mut ui, &session);
            assert!(shown["backup"]["roots_error"].is_null());
        }
        assert!(!ui.old_words(&mut session, b"private secret words"));
        let shown = page(&mut ui, &session);
        assert!(shown["backup"]["roots_error"].is_string());
        assert!(!shown.to_string().contains("private secret"));
        assert!(commands.try_recv().is_err());
        let key = im_core::backup::RecoveryKey::generate().unwrap();
        assert!(ui.old_words(&mut session, key.words().as_bytes()));
        use crate::worker::{Command, Event};
        let sent = commands.try_recv();
        assert!(matches!(sent, Ok(Command::TakeRoots { .. })));
        assert_eq!(
            page(&mut ui, &session)["backup"]["roots_pending"],
            true
        );
        events.send(Event::RootsTaken(Err("other words"))).unwrap();
        session.tick();
        let shown = page(&mut ui, &session);
        assert_eq!(shown["backup"]["roots_error"], "other words");
        assert_eq!(shown["backup"]["panel"], "words");
        let roots = im_core::client::Roots { chats: 3, kept: 0 };
        events.send(Event::RootsTaken(Ok(roots))).unwrap();
        session.tick();
        assert!(page(&mut ui, &session)["backup"]["panel"].is_null());
    }

    #[test]
    fn lost_words_ask_before_a_key_with_a_loss() {
        let (mut session, commands, _events) = session();
        session.state.backup.key = true;
        session.state.backup.words_needed = true;
        session.state.backup.without_root = 3;
        let mut ui = SettingsPresentation::open(&mut session).unwrap();
        let run = |ui: &mut SettingsPresentation,
                   session: &mut Session,
                   op: &str| {
            let request = json!({ "op": op }).to_string();
            assert!(ui.request(session, request.as_bytes()));
            page(ui, session)["backup"].clone()
        };
        // no yes with no question
        run(&mut ui, &mut session, "backup_old");
        let shown = run(&mut ui, &mut session, "backup_accept_loss");
        assert_eq!(shown["panel"], "words");
        assert!(session.state.key_form.is_none());
        let shown = run(&mut ui, &mut session, "backup_lost");
        assert_eq!(shown["panel"], "loss");
        let text =
            recovery::loss_text(recovery::Loss { chats: 3, copy: true });
        assert_eq!(shown["loss_text"], text);
        assert!(shown["asked"].is_null());
        let shown = run(&mut ui, &mut session, "backup_accept_loss");
        assert_eq!(shown["panel"], "key");
        let words = ui.flow.recovery_words(&session).unwrap();
        let all: Vec<&str> = words.split(' ').collect();
        let asked = ui.flow.recovery_asked(&session).unwrap();
        let right = asked.map(|place| all[place - 1]).join(" ");
        assert!(ui.recovery_check(&mut session, right.into()));
        assert!(matches!(
            commands.try_recv(),
            Ok(crate::worker::Command::RecoveryKeyWithLoss(_))
        ));
    }
}
