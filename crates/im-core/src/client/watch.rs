//! What a client watches: the logs of each server that names
//! `watch-v1`, with their read tokens and cursors, and a connection of
//! its own for the wait. A server with no `watch-v1` is polled.

use super::gateway::GatewayId;
use super::state::{Stage, State};
use super::Client;
use crate::mailbox::Mailbox;
use anyhow::Result;
use im_wire::{WatchLog, MAX_WATCH_LOGS};
use std::collections::BTreeMap;

/// The feature of a server that answers `watch`.
pub const WATCH_FEATURE: &str = "watch-v1";

/// The logs to watch on one server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchTarget {
    pub gateway: GatewayId,
    pub logs: Vec<WatchLog>,
}

// The logs that a pass reads on each gateway: each ready chat, and the
// self group.
fn logs_by_gateway(state: &State) -> BTreeMap<GatewayId, Vec<WatchLog>> {
    let mut by: BTreeMap<GatewayId, Vec<WatchLog>> = BTreeMap::new();
    for chat in &state.chats {
        let (Stage::Ready, Some(log)) = (&chat.stage, &chat.log) else {
            continue;
        };
        if chat.saved {
            continue;
        }
        by.entry(chat.gateway).or_default().push(WatchLog {
            log: log.log.clone(),
            read: log.read.clone(),
            after: chat.cursor,
        });
    }
    if let Some(own) = &state.own {
        if let Some(log) = &own.log {
            by.entry(own.gateway).or_default().push(WatchLog {
                log: log.log.clone(),
                read: log.read.clone(),
                after: own.cursor,
            });
        }
    }
    by.retain(|_, logs| {
        logs.truncate(MAX_WATCH_LOGS);
        !logs.is_empty()
    });
    by
}

impl Client {
    /// The logs to watch on each server that names `watch-v1`. A server
    /// that is down now is left out; the next list has it again.
    pub fn watch_list(&mut self) -> Result<Vec<WatchTarget>> {
        let state = self.state()?;
        let mut targets = Vec::new();
        for (gateway, logs) in logs_by_gateway(&state) {
            let watched = self
                .mailboxes
                .features(&state, gateway)
                .is_ok_and(|features| features.contains(WATCH_FEATURE));
            if watched {
                targets.push(WatchTarget { gateway, logs });
            }
        }
        Ok(targets)
    }

    /// The servers that the worker polls each second, as before: those
    /// with logs of this profile that name no `watch-v1`, and those of a
    /// chat whose join is not done (its answer comes to no log of ours).
    pub fn polled_gateways(&mut self) -> Result<Vec<GatewayId>> {
        let state = self.state()?;
        let mut polled: Vec<GatewayId> = state
            .chats
            .iter()
            .filter(|chat| {
                !matches!(chat.stage, Stage::Ready | Stage::Closed)
            })
            .map(|chat| chat.gateway)
            .collect();
        for gateway in logs_by_gateway(&state).into_keys() {
            let watched = self
                .mailboxes
                .features(&state, gateway)
                .is_ok_and(|features| features.contains(WATCH_FEATURE));
            if !watched {
                polled.push(gateway);
            }
        }
        polled.sort_unstable();
        polled.dedup();
        Ok(polled)
    }

    /// A connection of its own for the `watch` of one server, so that a
    /// wait never holds up the requests of a sync pass.
    pub fn watch_mailbox(
        &mut self,
        gateway: GatewayId,
    ) -> Result<Box<dyn Mailbox>> {
        let state = self.state()?;
        self.mailboxes.apart(&state, gateway)
    }
}
