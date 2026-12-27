//! Device-local server names in the encrypted vault.
use super::{state::State, Client, GatewayId, ServerKey};
use crate::vault::{record_get, record_put};
use anyhow::{ensure, Result};
use std::collections::BTreeMap;

pub(super) const RECORD: &str = "server-aliases-v1";
const LEGACY: &str = "gateway-aliases-v1";
pub(super) type Aliases = BTreeMap<ServerKey, String>;
fn convert(legacy: BTreeMap<GatewayId, String>, state: &State) -> Aliases {
    legacy
        .into_iter()
        .filter_map(|(id, alias)| {
            state
                .gateway(id)
                .ok()
                .map(|g| (ServerKey(g.connection.pin.0), alias))
        })
        .collect()
}
fn aliases(conn: &rusqlite::Connection, state: &State) -> Result<Aliases> {
    if let Some(aliases) = record_get(conn, RECORD)? {
        return Ok(aliases);
    }
    Ok(convert(record_get(conn, LEGACY)?.unwrap_or_default(), state))
}
pub(super) fn view_aliases(
    vault: &crate::vault::Vault,
    state: &State,
) -> Result<Aliases> {
    if let Some(aliases) = vault.get(RECORD)? {
        return Ok(aliases);
    }
    Ok(convert(vault.get(LEGACY)?.unwrap_or_default(), state))
}
fn save_aliases(
    conn: &rusqlite::Connection,
    aliases: &Aliases,
) -> Result<()> {
    record_put(conn, RECORD, aliases)?;
    crate::vault::record_delete_prefix(conn, LEGACY)?;
    Ok(())
}
impl Client {
    /// Compatibility entry point for old local storage slots.
    pub fn set_gateway_alias(
        &mut self,
        id: GatewayId,
        name: Option<&str>,
    ) -> Result<()> {
        let key = ServerKey(self.state()?.gateway(id)?.connection.pin.0);
        self.set_server_alias(key, name)
    }
    pub fn set_server_alias(
        &mut self,
        key: ServerKey,
        name: Option<&str>,
    ) -> Result<()> {
        let name = name.map(str::trim).filter(|s| !s.is_empty());
        if let Some(name) = name {
            ensure!(
                crate::group::valid_title(name),
                "invalid server alias"
            );
        }
        self.vault.transaction(|conn| {
            let state = State::load(conn)?;
            state.id_for_key(key)?;
            let mut current = aliases(conn, &state)?;
            current.retain(|key, _| state.id_for_key(*key).is_ok());
            if let Some(name) = name {
                current.insert(key, name.to_owned());
            } else {
                current.remove(&key);
            }
            save_aliases(conn, &current)
        })
    }
}

impl super::state::State {
    pub(super) fn gateway_remove_problem(
        &self,
        id: GatewayId,
    ) -> Option<&'static str> {
        if self.gateway(id).is_err() {
            return Some("This server is no longer available");
        }
        if self.own.as_ref().is_some_and(|own| own.gateway == id) {
            return Some("Device setup or sync uses this server");
        }
        if self.chats.iter().any(|chat| chat.gateway == id) {
            return Some("Remove this server's chats first");
        }
        if self.returning.iter().any(|one| one.gateway == id) {
            return Some("Remove this server's chats first");
        }
        if self.chats.is_empty()
            && self.own.is_none()
            && self.outbox.is_empty()
            && !self.gateways.iter().any(|g| {
                g.id != id
                    && (g.enrollment.is_some() || g.registration.is_some())
            })
        {
            return Some(
                "Keep a server with saved access in this profile",
            );
        }
        if self.gateways.len() <= 1 {
            return Some("Keep at least one server in this profile");
        }
        None
    }
}

impl Client {
    /// Forgets an unused server on this device. It makes no network request.
    /// The transaction rechecks chats and own-device bindings.
    pub fn remove_gateway(&mut self, id: GatewayId) -> Result<()> {
        let key = ServerKey(self.state()?.gateway(id)?.connection.pin.0);
        self.remove_server(key)
    }
    /// Drops this server's cached mailbox before the next sync pass.
    pub fn reconnect_server(&mut self, key: ServerKey) -> Result<()> {
        let id = self.state()?.id_for_key(key)?;
        self.mailboxes.forget(id);
        self.status.remove(&id);
        Ok(())
    }

    pub fn remove_server(&mut self, key: ServerKey) -> Result<()> {
        let id = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let id = state.id_for_key(key)?;
            if let Some(problem) = state.gateway_remove_problem(id) {
                anyhow::bail!(problem);
            }
            let pin = state.gateway(id)?.connection.pin.clone();
            if let Some(own) = state.own.as_mut() {
                own.outbox.retain(|item| !matches!(item, super::transfer::SelfApp::Gateway { grant, .. } if grant.pin == pin));
            }
            let mut current = aliases(conn, &state)?;
            current.remove(&key);
            save_aliases(conn, &current)?;
            state.gateways.retain(|gateway| gateway.id != id);
            super::appearance::forget_gateway(conn, key)?;
            state.save(conn)?;
            Ok(id)
        })?;
        self.mailboxes.forget(id);
        self.status.remove(&id);
        self.dry.remove(&id);
        self.keyed.remove(&id);
        self.balances.remove(&id);
        Ok(())
    }
}

impl Client {
    pub fn create_group_at(
        &mut self,
        key: ServerKey,
        title: &str,
    ) -> Result<super::ChatId> {
        let id = self.state()?.id_for_key(key)?;
        self.create_group_on(id, title)
    }
}
