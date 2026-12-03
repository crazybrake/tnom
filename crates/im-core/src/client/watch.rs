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

/// What the worker does for the servers of a profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchPlan {
    /// The servers with `watch-v1`, each with its logs.
    pub targets: Vec<WatchTarget>,
    /// A server that answers with no `watch-v1`, or a join that waits
    /// for its answer: a pass each second, as before.
    pub polled: bool,
    /// A server that does not answer now: a pass after a pause.
    pub down: bool,
}

// The logs that the watch of each gateway covers: each ready chat, each
// chat whose code waits for a join (the post comes to a box of its
// log), and the self group.
fn logs_by_gateway(state: &State) -> BTreeMap<GatewayId, Vec<WatchLog>> {
    let mut by: BTreeMap<GatewayId, Vec<WatchLog>> = BTreeMap::new();
    for chat in &state.chats {
        let watched =
            matches!(chat.stage, Stage::Ready | Stage::Creating { .. });
        let Some(log) = chat.log.as_ref().filter(|_| watched) else {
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
    /// What to watch, and whether to poll: one `hello` at most for each
    /// server (its features are kept with its connection).
    pub fn watch_plan(&mut self) -> Result<WatchPlan> {
        let state = self.state()?;
        let mut plan = WatchPlan::default();
        let joining: Vec<GatewayId> = state
            .chats
            .iter()
            .filter(|chat| {
                !matches!(
                    chat.stage,
                    Stage::Ready | Stage::Closed | Stage::Creating { .. }
                )
            })
            .map(|chat| chat.gateway)
            .collect();
        let mut gateways = logs_by_gateway(&state);
        for gateway in &joining {
            gateways.entry(*gateway).or_default();
        }
        for (gateway, logs) in gateways {
            match self.mailboxes.features(&state, gateway) {
                Err(_) => plan.down = true,
                Ok(features) if !features.contains(WATCH_FEATURE) => {
                    plan.polled = true;
                }
                Ok(_) => {
                    plan.polled |= joining.contains(&gateway);
                    if !logs.is_empty() {
                        plan.targets.push(WatchTarget { gateway, logs });
                    }
                }
            }
        }
        Ok(plan)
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
