//! Shared connection and history text for all clients.
use crate::state::AppState;
use crate::text::clean_text;
use im_core::client::{GatewayView, HistoryPhase};

fn connected(state: &AppState, gateway: &GatewayView) -> bool {
    state.online.is_some()
        && !state.connection_pending
        && gateway.confirmed
        && gateway.problem.is_none()
        && gateway.halted.is_none()
}

pub fn summary(state: &AppState) -> String {
    let servers = &state.snapshot.gateways;
    if servers.is_empty() {
        return "No servers".into();
    }
    if state.connection_pending {
        return "Checking server connections…".into();
    }
    if state.online.is_none() {
        return "Connecting to servers…".into();
    }
    let count = servers.iter().filter(|g| connected(state, g)).count();
    if servers.len() == 1 && count == 1 {
        "Connected".into()
    } else {
        format!("{count} of {} servers connected", servers.len())
    }
}

pub fn server_lines(state: &AppState) -> Vec<(String, String)> {
    state
        .snapshot
        .gateways
        .iter()
        .map(|gateway| {
            let name = clean_text(gateway.display_name());
            let endpoint = clean_text(&gateway.endpoint);
            let label = if endpoint.is_empty() || endpoint == name {
                name
            } else {
                format!("{name} ({endpoint})")
            };
            let text = if gateway.halted.is_some() {
                "Stopped · Check server access"
            } else if state.connection_pending {
                "Checking connection…"
            } else if state.online.is_none() {
                "Connecting…"
            } else if gateway.problem
                == Some(im_core::client::Problem::WaitingForTor)
            {
                "Waiting for Tor…"
            } else if gateway.problem
                == Some(im_core::client::Problem::Connecting)
            {
                "Connecting…"
            } else if gateway.problem.is_some() {
                if state.connecting {
                    "Reconnecting… · Retrying automatically"
                } else {
                    "Unavailable · Retrying automatically"
                }
            } else if !gateway.confirmed {
                "No connection confirmed yet"
            } else {
                "Connected"
            };
            (label, text.into())
        })
        .collect()
}

pub fn history_line(state: &AppState) -> Option<String> {
    use HistoryPhase::*;
    let history = state.snapshot.history.as_ref()?;
    if history.phase == Complete {
        return Some("History received".into());
    }
    let source = clean_text(&history.from);
    if history.failed || history.phase == Failed {
        return Some(format!(
            "History from {source} failed · Get older messages to retry"
        ));
    }
    let work = match history.phase {
        Queued => "History queued for linked devices".into(),
        WaitingChats(count) => format!(
            "History from {source} · Waiting for {count} chat transfers"
        ),
        WaitingSource => format!("Waiting for history from {source}"),
        Receiving { parts: 0 } => {
            format!("Waiting for history from {source} · 0 parts received")
        }
        Receiving { parts } => {
            format!("History from {source} · {parts} parts received")
        }
        Sending { .. } => "Sending history to linked devices".into(),
        Failed | Complete => unreachable!(),
    };
    let gateway =
        state.snapshot.gateways.iter().find(|g| g.id == history.gateway);
    let reason = match gateway {
        Some(g) if g.halted.is_some() => Some(format!(
            "Stopped on {} · Check server access",
            clean_text(g.display_name())
        )),
        Some(g) if !connected(state, g) => Some(format!(
            "Waiting for server {} · Retrying automatically",
            clean_text(g.display_name())
        )),
        None => Some("Waiting for history server".into()),
        _ => None,
    };
    Some(match reason {
        Some(reason) => format!("{work} · {reason}"),
        None => work,
    })
}

/// Known blockers only; an absent offer is not a diagnosed network fault.
pub fn history_details(state: &AppState) -> Vec<String> {
    use im_core::client::TransferState;
    let Some(history) = &state.snapshot.history else {
        return Vec::new();
    };
    history
        .waiting_chats
        .iter()
        .filter_map(|id| {
            let chat =
                state.snapshot.chats.iter().find(|c| &c.id == id)?;
            let label = clean_text(&chat.label);
            let gateway = crate::text::chat_gateway(&state.snapshot, chat);
            let server = gateway
                .map(|g| clean_text(g.display_name()))
                .unwrap_or_else(|| clean_text(&chat.gateway));
            let reason = match state
                .snapshot
                .transfers
                .iter()
                .find(|t| &t.chat == id)
                .map(|t| &t.state)
            {
                Some(TransferState::OldPeer(person)) => format!(
                    "Waiting for an updated client from {}",
                    clean_text(person)
                ),
                Some(TransferState::ReadOnly) => {
                    "Waiting for permission to add this device".into()
                }
                Some(TransferState::Unproved) => {
                    "Waits until another member writes".into()
                }
                _ if gateway.is_some_and(|g| g.halted.is_some()) => {
                    "Server access stopped".into()
                }
                _ if gateway.is_some_and(|g| g.problem.is_some()) => {
                    "Server unavailable · Retrying automatically".into()
                }
                _ => "Chat transfer pending".into(),
            };
            Some(format!("{label} on {server}: {reason}"))
        })
        .collect()
}
