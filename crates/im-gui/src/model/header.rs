//! The two lines of the chat header.
use im_app::text::clean_text;
use im_core::client::{ChatView, Verification};
use im_core::group::{GroupKind, Rights};

/// The grey line under the title. A link problem comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subtitle {
    None,
    /// The member count, the own name in the group, which the other
    /// members see, and the join requests that wait for the own answer.
    Members(usize, Option<String>, usize),
    NotVerified,
    KeyChanged,
    Offline,
    Connecting,
}

impl Subtitle {
    pub fn text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Members(count, own, requests) => {
                let count = match count {
                    1 => "1 member".to_owned(),
                    n => format!("{n} members"),
                };
                let own = own.as_deref().unwrap_or("no name");
                let waiting = match requests {
                    0 => String::new(),
                    1 => " · 1 request".to_owned(),
                    n => format!(" · {n} requests"),
                };
                format!("{count} · you: {own}{waiting}")
            }
            Self::NotVerified => "not verified".to_owned(),
            Self::KeyChanged => "identity changed".to_owned(),
            Self::Offline => "offline".to_owned(),
            Self::Connecting => "connecting".to_owned(),
        }
    }

    pub fn phone_text(&self) -> String {
        match self {
            Self::Connecting => "Connecting…".into(),
            Self::Members(1, _, _) => "1 member".into(),
            Self::Members(count, _, _) => format!("{count} members"),
            _ => self.text(),
        }
    }

    /// True for a line in the warning color.
    pub fn warns(&self) -> bool {
        matches!(
            self,
            Self::NotVerified | Self::KeyChanged | Self::Offline
        )
    }
}

pub fn header_lines(
    chat: &ChatView,
    online: Option<bool>,
) -> (String, Subtitle) {
    let title = clean_text(&chat.label);
    let subtitle = match (online, chat.kind, chat.verification) {
        (Some(false), _, _) => Subtitle::Offline,
        (None, _, _) => Subtitle::Connecting,
        (_, GroupKind::Group, _) => Subtitle::Members(
            chat.members.len(),
            chat.own_name.as_deref().map(clean_text),
            if chat.rights.has(Rights::INVITE) {
                chat.requests.len()
            } else {
                0
            },
        ),
        (_, _, Verification::Unverified) => Subtitle::NotVerified,
        (_, _, Verification::KeyChanged) => Subtitle::KeyChanged,
        (_, _, Verification::Verified) => Subtitle::None,
    };
    (title, subtitle)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TorConnection {
    Connecting(u8),
    Failed,
}

impl TorConnection {
    pub fn connecting(&self) -> bool {
        matches!(self, Self::Connecting(_))
    }
    pub fn text(&self) -> String {
        match self {
            Self::Connecting(progress) => {
                format!("Connecting… {}%", (*progress).min(100))
            }
            Self::Failed => "Tor connection failed".into(),
        }
    }
    pub fn short_text(&self) -> &'static str {
        match self {
            Self::Connecting(_) => "Connecting…",
            Self::Failed => "Tor error",
        }
    }
}

/// A Tor hint for the app, or only for this chat's onion gateway.
pub fn tor_connection(
    state: &im_app::state::AppState,
    chat: Option<&ChatView>,
) -> Option<TorConnection> {
    if let Some(chat) = chat {
        let gateway = im_app::text::chat_gateway(&state.snapshot, chat)?;
        if !im_core::mailbox::is_onion_endpoint(&gateway.endpoint) {
            return None;
        }
    }
    match state.tor {
        im_app::state::TorStatus::Connecting(progress) => {
            Some(TorConnection::Connecting(progress))
        }
        im_app::state::TorStatus::Failed(_) => Some(TorConnection::Failed),
        _ => None,
    }
}

/// Phone-only service progress; the last health stays unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhoneConnection {
    Attempt { retry: bool, active: bool },
    Tor(u8),
    Waiting { partial: bool },
}

impl PhoneConnection {
    pub fn warns(&self) -> bool {
        matches!(self, Self::Waiting { .. })
    }

    pub fn connecting(&self) -> bool {
        matches!(self, Self::Attempt { active: true, .. } | Self::Tor(_))
    }

    pub fn short_text(&self) -> String {
        match self {
            Self::Attempt { retry: true, .. } => "Reconnecting…".into(),
            Self::Attempt { .. } => "Connecting…".into(),
            Self::Tor(progress) => {
                format!("Connecting to Tor… {}%", (*progress).min(100))
            }
            Self::Waiting { partial: true } => {
                "Some servers unavailable".into()
            }
            Self::Waiting { .. } => "Server unavailable".into(),
        }
    }

    pub fn detail(&self) -> Option<&'static str> {
        matches!(self, Self::Waiting { .. })
            .then_some("Retrying automatically")
    }

    pub fn text(&self) -> String {
        let primary = self.short_text();
        match self.detail() {
            Some(detail) => format!("{primary} · {detail}"),
            None => primary,
        }
    }
}

/// A pending foreground refresh takes precedence over old health.
pub fn phone_connection(
    state: &im_app::state::AppState,
    chat: Option<&ChatView>,
) -> Option<PhoneConnection> {
    if state.snapshot.removed {
        return None;
    }
    let gateway = chat.and_then(|chat| {
        im_app::text::chat_gateway(&state.snapshot, chat)
    });
    if gateway.is_some_and(|gateway| gateway.halted.is_some()) {
        return None;
    }
    let online = chat.map_or(state.online, |chat| state.chat_online(chat));
    let failed = if chat.is_some() {
        online == Some(false)
    } else {
        online == Some(false)
            || state.snapshot.gateways.iter().any(|gateway| {
                gateway.problem.is_some() && gateway.halted.is_none()
            })
    };
    let onion = gateway.map_or_else(
        || {
            chat.is_none()
                && state.snapshot.gateways.iter().any(|g| {
                    g.halted.is_none()
                        && im_core::mailbox::is_onion_endpoint(&g.endpoint)
                        && (state.connection_pending
                            || g.problem.is_some()
                            || online.is_none())
                })
        },
        |g| im_core::mailbox::is_onion_endpoint(&g.endpoint),
    );
    if onion && state.connecting {
        if let im_app::state::TorStatus::Connecting(progress) = state.tor {
            return Some(PhoneConnection::Tor(progress));
        }
    }
    if !failed && !state.connection_pending && online.is_some() {
        return None;
    }
    if state.connecting || state.connection_pending || online.is_none() {
        Some(PhoneConnection::Attempt {
            retry: online.is_some(),
            active: state.connecting,
        })
    } else {
        Some(PhoneConnection::Waiting {
            partial: chat.is_none() && online == Some(true),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, group, request};

    #[test]
    fn a_group_shows_the_member_count() {
        let team = group("g", "Team", 1);
        let (title, subtitle) = header_lines(&team, Some(true));
        assert_eq!(title, "Team");
        assert_eq!(subtitle.text(), "0 members · you: no name");
        let one = Subtitle::Members(1, Some("Ann".into()), 0);
        assert_eq!(one.text(), "1 member · you: Ann");
    }

    #[test]
    fn a_group_shows_the_own_name_that_others_see() {
        let mut team = group("g", "Team", 1);
        team.own_name = Some("Al\u{202e}ice".into());
        let (_, subtitle) = header_lines(&team, Some(true));
        assert_eq!(
            subtitle,
            Subtitle::Members(0, Some("Al ice".into()), 0)
        );
    }

    #[test]
    fn the_header_counts_the_requests() {
        let mut team = group("g", "Team", im_core::group::Rights::INVITE);
        team.requests = vec![request("ann"), request("bob")];
        let (_, subtitle) = header_lines(&team, Some(true));
        assert_eq!(
            subtitle.text(),
            "0 members · you: no name · 2 requests"
        );
        let mut plain = team.clone();
        plain.rights = im_core::group::Rights(0);
        let (_, subtitle) = header_lines(&plain, Some(true));
        assert_eq!(subtitle.text(), "0 members · you: no name");
    }

    #[test]
    fn a_direct_chat_shows_its_verification() {
        let mut bob = chat("b", "Bob");
        assert_eq!(header_lines(&bob, Some(true)).1, Subtitle::None);
        bob.verification = Verification::Unverified;
        assert_eq!(
            header_lines(&bob, Some(true)).1,
            Subtitle::NotVerified
        );
        bob.verification = Verification::KeyChanged;
        assert_eq!(header_lines(&bob, Some(true)).1, Subtitle::KeyChanged);
    }

    #[test]
    fn offline_comes_first() {
        let team = group("g", "Team", 1);
        assert_eq!(header_lines(&team, Some(false)).1, Subtitle::Offline);
        assert_eq!(header_lines(&team, None).1, Subtitle::Connecting);
    }
}

#[cfg(test)]
mod phone_subtitle_tests {
    use super::*;
    #[test]
    fn phone_header_keeps_member_count_without_own_name() {
        let subtitle =
            Subtitle::Members(3, Some("A long own name".into()), 4);
        assert_eq!(subtitle.phone_text(), "3 members");
        assert!(subtitle.text().contains("A long own name"));
        assert_eq!(Subtitle::Offline.phone_text(), "offline");
    }

    #[test]
    fn phone_tor_connection_is_visible_until_ready() {
        use crate::model::fixtures::{chat, gateway, state};
        use im_app::state::TorStatus;
        let mut chat = chat("a", "Ann");
        chat.gateway = "onion".into();
        let mut state = state(vec![chat.clone()]);
        let mut server = gateway(1, "onion");
        server.endpoint = "example.onion:443".into();
        state.snapshot.gateways.push(server);
        state.online = Some(false);
        state.tor = TorStatus::Connecting(37);
        let hint = tor_connection(&state, Some(&chat)).unwrap();
        assert!(hint.connecting());
        assert!(hint.text().contains("Connecting…"));
        assert!(hint.text().contains("37%"));
        assert!(tor_connection(&state, None).is_some());
        state.tor = TorStatus::Ready;
        assert!(tor_connection(&state, Some(&chat)).is_none());
    }

    #[test]
    fn phone_tor_connection_keeps_direct_chat_status_independent() {
        use crate::model::fixtures::{chat, gateway, state};
        let mut chat = chat("a", "Ann");
        chat.gateway = "direct".into();
        let mut state = state(vec![chat.clone()]);
        let mut server = gateway(1, "direct");
        server.endpoint = "example.test:443".into();
        state.snapshot.gateways.push(server);
        state.tor = im_app::state::TorStatus::Connecting(0);
        assert!(tor_connection(&state, Some(&chat)).is_none());
        assert!(tor_connection(&state, None).is_some());
    }

    #[test]
    fn phone_tor_connection_failure_replaces_the_busy_status() {
        let mut state = crate::model::fixtures::state(Vec::new());
        state.tor = im_app::state::TorStatus::Failed("fixture".into());
        let hint = tor_connection(&state, None).unwrap();
        assert!(!hint.connecting());
        assert_eq!(hint.text(), "Tor connection failed");
        state.tor = im_app::state::TorStatus::Off;
        assert!(tor_connection(&state, None).is_none());
    }
}

#[cfg(test)]
mod phone_connection_tests {
    use super::*;
    use crate::model::fixtures::{chat, gateway, state};
    use im_core::client::Problem;

    #[test]
    fn phone_connection_does_not_reuse_online_after_a_pause() {
        let chat = chat("a", "Ann");
        let mut state = state(vec![chat.clone()]);
        state.online = Some(true);
        state.connection_pending = true;
        let hint = phone_connection(&state, Some(&chat)).unwrap();
        assert_eq!(hint.text(), "Reconnecting…");
        assert!(!hint.connecting());
        state.connecting = true;
        assert!(phone_connection(&state, Some(&chat))
            .unwrap()
            .connecting());
        state.connection_pending = false;
        assert!(phone_connection(&state, Some(&chat)).is_none());
    }

    #[test]
    fn phone_connection_tracks_attempt_wait_retry_and_recovery() {
        let chat = chat("a", "Ann");
        let mut state = state(vec![chat.clone()]);
        state.online = None;
        state.connecting = true;
        let hint = phone_connection(&state, Some(&chat)).unwrap();
        assert_eq!(hint.text(), "Connecting…");
        assert!(hint.connecting());
        state.online = Some(false);
        state.connecting = false;
        let hint = phone_connection(&state, Some(&chat)).unwrap();
        assert_eq!(
            hint.text(),
            "Server unavailable · Retrying automatically"
        );
        assert!(!hint.connecting());
        state.connecting = true;
        let hint = phone_connection(&state, Some(&chat)).unwrap();
        assert_eq!(hint.text(), "Reconnecting…");
        assert!(hint.connecting());
        state.online = Some(true);
        assert!(phone_connection(&state, Some(&chat)).is_none());
        assert!(phone_connection(&state, None).is_none());
    }

    #[test]
    fn phone_connection_keeps_healthy_servers_independent() {
        let mut good = chat("a", "Ann");
        good.gateway = "good".into();
        let mut bad = chat("b", "Bob");
        bad.gateway = "bad".into();
        let mut state = state(vec![good.clone(), bad.clone()]);
        let mut down = gateway(2, "bad");
        down.problem = Some(Problem::Unavailable);
        state.snapshot.gateways = vec![gateway(1, "good"), down];
        state.online = Some(true);
        assert!(phone_connection(&state, Some(&good)).is_none());
        assert_eq!(
            phone_connection(&state, Some(&bad)).unwrap().text(),
            "Server unavailable · Retrying automatically"
        );
        assert_eq!(
            phone_connection(&state, None).unwrap().text(),
            "Some servers unavailable · Retrying automatically"
        );
        state.connecting = true;
        assert!(phone_connection(&state, Some(&good)).is_none());
        assert_eq!(
            phone_connection(&state, Some(&bad)).unwrap().text(),
            "Reconnecting…"
        );
    }

    #[test]
    fn phone_connection_shows_tor_only_during_an_affected_attempt() {
        let mut onion = chat("a", "Ann");
        onion.gateway = "onion".into();
        let mut direct = chat("b", "Bob");
        direct.gateway = "direct".into();
        let mut state = state(vec![onion.clone(), direct.clone()]);
        let mut server = gateway(1, "onion");
        server.endpoint = "example.onion:443".into();
        server.problem = Some(Problem::WaitingForTor);
        state.snapshot.gateways = vec![server, gateway(2, "direct")];
        state.online = Some(true);
        state.tor = im_app::state::TorStatus::Connecting(37);
        state.connecting = true;
        assert_eq!(
            phone_connection(&state, Some(&onion)).unwrap().text(),
            "Connecting to Tor… 37%"
        );
        assert!(phone_connection(&state, Some(&direct)).is_none());
        state.connecting = false;
        state.tor = im_app::state::TorStatus::Failed("fixture".into());
        let hint = phone_connection(&state, Some(&onion)).unwrap();
        assert!(!hint.connecting());
        assert!(hint.text().contains("Retrying automatically"));
        state.tor = im_app::state::TorStatus::Connecting(37);
        assert!(!phone_connection(&state, Some(&onion))
            .unwrap()
            .connecting());
    }
}

#[cfg(test)]
mod sync_visibility_tests {
    use crate::model::fixtures::{gateway, state};
    use im_app::sync_status::{history_line, server_lines, summary};
    use im_core::client::{HistoryPhase, HistoryView, Problem};

    #[test]
    fn partial_availability_does_not_hide_history_waiting() {
        let mut state = state(Vec::new());
        state.online = Some(true);
        let mut down = gateway(2, "Second");
        down.endpoint = "second.test:443".into();
        down.problem = Some(Problem::Unavailable);
        state.snapshot.gateways = vec![gateway(1, "First"), down];
        state.snapshot.history = Some(HistoryView {
            from: "Laptop".into(),
            failed: false,
            gateway: 2,
            waiting_chats: Vec::new(),
            phase: HistoryPhase::Receiving { parts: 3 },
        });
        assert_eq!(summary(&state), "1 of 2 servers connected");
        let lines = server_lines(&state);
        assert!(lines[0].1.contains("Connected"));
        assert!(lines[1].1.contains("Retrying automatically"));
        let history = history_line(&state).unwrap();
        assert!(history.contains("Second"));
        assert!(history.contains("3 parts received"));
        state.snapshot.history.as_mut().unwrap().phase =
            HistoryPhase::Complete;
        assert_eq!(history_line(&state).unwrap(), "History received");
    }

    #[test]
    fn foreground_refresh_never_claims_server_confirmation() {
        let mut state = state(Vec::new());
        state.online = Some(true);
        state.snapshot.gateways = vec![gateway(1, "First")];
        state.connection_pending = true;
        assert!(summary(&state).contains("Checking"));
        assert!(!server_lines(&state)[0].1.contains("Connected"));
    }
    #[test]
    fn known_history_blockers_name_the_chat_and_peer() {
        use crate::model::fixtures::chat;
        use im_core::client::{TransferState, TransferView};
        let mut room = chat("room", "Research");
        room.gateway = "First".into();
        let mut state = state(vec![room]);
        state.online = Some(true);
        state.snapshot.gateways = vec![gateway(1, "First")];
        state.snapshot.transfers = vec![TransferView {
            chat: "room".into(),
            state: TransferState::OldPeer("Ann".into()),
        }];
        state.snapshot.history = Some(HistoryView {
            from: "Laptop".into(),
            failed: false,
            gateway: 1,
            phase: HistoryPhase::WaitingChats(1),
            waiting_chats: vec!["room".into()],
        });
        let details = im_app::sync_status::history_details(&state);
        assert_eq!(details.len(), 1);
        assert!(details[0].contains("Research on First"));
        assert!(details[0].contains("Ann"));
        state.snapshot.history.as_mut().unwrap().waiting_chats.clear();
        assert!(im_app::sync_status::history_details(&state).is_empty());
    }

    #[test]
    fn an_uncontacted_server_is_not_reported_as_connected() {
        let mut state = state(Vec::new());
        state.online = Some(true);
        let good = gateway(1, "First");
        let mut unknown = gateway(2, "New server");
        unknown.confirmed = false;
        state.snapshot.gateways = vec![good, unknown];
        assert_eq!(summary(&state), "1 of 2 servers connected");
        assert!(server_lines(&state)[1].1.contains("No connection"));
    }
}
