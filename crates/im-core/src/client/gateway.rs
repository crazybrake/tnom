//! The gateways of a profile: the servers where its logs live.

use super::{state::State, ConnectionInfo, DeviceProblem};
use anyhow::{anyhow, Result};
use im_wire::{
    AccessToken, KeyId, PublicKey, SignedKeyList, Token, TokenKind,
};
use serde::{Deserialize, Serialize};

/// Legacy local storage slot. New server-facing operations use ServerKey.
pub type GatewayId = u32;

/// The pinned TLS fingerprint already carried by server invitations.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub struct ServerKey(pub [u8; 32]);
impl From<ServerKey> for String {
    fn from(key: ServerKey) -> String {
        hex::encode(key.0)
    }
}
impl TryFrom<String> for ServerKey {
    type Error = &'static str;
    fn try_from(text: String) -> std::result::Result<Self, Self::Error> {
        let mut bytes = [0; 32];
        hex::decode_to_slice(text, &mut bytes)
            .map_err(|_| "invalid server fingerprint")?;
        Ok(Self(bytes))
    }
}
impl std::str::FromStr for ServerKey {
    type Err = &'static str;
    fn from_str(text: &str) -> std::result::Result<Self, Self::Err> {
        Self::try_from(text.to_owned())
    }
}
impl std::fmt::Display for ServerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

/// The profile has no way to pay for a new log on a gateway, or it
/// cannot ask a member for access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessProblem {
    NoAccess,
    /// The asked member named no `access-v1` in the chat.
    OldPeer,
    /// The gateway has no invitation left for this person now.
    NoBudget,
    /// The gateway refused the right that a grant needs.
    Refused,
    /// The profile has access (an enrollment) but no registration:
    /// the gateway has no invitation budget for it.
    NoRegistration,
    /// The asker already has a registration on the gateway: a grant
    /// would spend an invitation of the asked person for nothing.
    HasAccess,
}

pub const CHOOSE_SERVER_TEXT: &str = "Choose a server for this operation";

pub const NO_ACCESS_TEXT: &str =
    "You have no access to this server. Ask a member for access.";

pub const HAS_ACCESS_TEXT: &str = "You already have access to this server";

pub const NO_REGISTRATION_TEXT: &str =
    "Invitations need a registration on this server; redeem a voucher";

impl AccessProblem {
    pub fn description(self) -> &'static str {
        match self {
            Self::NoAccess => NO_ACCESS_TEXT,
            Self::OldPeer => "This member's app cannot give access yet",
            Self::NoBudget => {
                "You have no invitations left on this server now"
            }
            Self::Refused => {
                "The server refused the invitation; try again later"
            }
            Self::NoRegistration => NO_REGISTRATION_TEXT,
            Self::HasAccess => HAS_ACCESS_TEXT,
        }
    }
}

impl std::fmt::Display for AccessProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for AccessProblem {}

fn default_batch() -> u32 {
    50
}

/// One server of the profile, with what the client keeps for it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Gateway {
    pub id: GatewayId,
    pub connection: ConnectionInfo,
    /// The shown name: the host part of the endpoint.
    pub name: String,
    /// The secret of the registration of this profile on the server.
    #[serde(default)]
    pub registration: Option<Token>,
    /// The secret of a `Redeem` whose result is not known. It is saved
    /// before the request and never leaves this device.
    #[serde(default)]
    pub pending: Option<Token>,
    /// None for a device that waits for a link.
    #[serde(default)]
    pub enrollment: Option<Token>,
    /// The profile started from a contact code or a group code on this
    /// gateway: with no secret it has no access, and it waits for no
    /// link.
    #[serde(default)]
    pub from_code: bool,
    /// A voucher made the registration here and the self group is not
    /// made yet: each sync tries again until it is.
    #[serde(default)]
    pub self_wanted: bool,
    /// The stock of chat tokens.
    #[serde(default)]
    pub chat: Vec<AccessToken>,
    /// The stock of invitation tokens.
    #[serde(default)]
    pub invite: Vec<AccessToken>,
    /// The rights that `MakeRight` is about to make, has made with no
    /// answer yet, or has made and the caller did not get. Each is
    /// saved before the request, so a restart sends the same hash. A
    /// stored right is never dropped before its end.
    #[serde(default)]
    pub rights: Vec<MakingRight>,
    /// The batch size that the server named.
    #[serde(default = "default_batch")]
    pub batch: u32,
    /// The token keys that this client saw on the server.
    #[serde(default)]
    pub keys: Vec<SeenKey>,
    /// The last key list that passed the checks.
    #[serde(default)]
    pub list: Option<SignedKeyList>,
    /// The list with the highest counter that a peer told and this
    /// gateway did not show yet.
    #[serde(default)]
    pub told: Option<SignedKeyList>,
    #[serde(default)]
    pub halted: Option<Halt>,
}

/// The secret of a right that is being made, its end, and its life.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MakingRight {
    pub secret: Token,
    pub expires_at: u64,
    /// The life that the caller asked for.
    pub life: u64,
    /// The server answered: it holds the hash.
    #[serde(default)]
    pub stored: bool,
    /// The ask whose grant in the outbox holds this right. Only the
    /// send of that grant drops it; `make_right` does not touch it.
    #[serde(default)]
    pub ask: Option<Token>,
}

/// A token key of a server.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SeenKey {
    pub kind: TokenKind,
    pub id: KeyId,
    pub public: PublicKey,
    pub starts_at: u64,
    pub ends_at: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum GatewayProblem {
    KeySplit,
    BadKey,
}

impl GatewayProblem {
    // The screens of access use it in a later stage.
    #[allow(dead_code)]
    pub fn description(self) -> &'static str {
        match self {
            Self::KeySplit => {
                "This server showed you a different token key; \
                 new chats on it are stopped"
            }
            Self::BadKey => "This server sent a damaged token key",
        }
    }
}

/// Why new chats on a gateway are stopped.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Halt {
    pub problem: GatewayProblem,
    /// The ID of the chat whose record showed the other key. None
    /// when the gateway itself showed it.
    pub chat: Option<String>,
    /// The two lists that do not agree: the proof of a split. A bad
    /// key has none.
    #[serde(default)]
    pub lists: Vec<SignedKeyList>,
}

impl Gateway {
    pub fn new(id: GatewayId, connection: ConnectionInfo) -> Self {
        let name = host_of(&connection.endpoint).to_owned();
        Self {
            id,
            connection,
            name,
            registration: None,
            pending: None,
            enrollment: None,
            self_wanted: false,
            from_code: false,
            chat: Vec::new(),
            invite: Vec::new(),
            rights: Vec::new(),
            batch: default_batch(),
            keys: Vec::new(),
            list: None,
            told: None,
            halted: None,
        }
    }
}

/// The host part of an endpoint `host:port`.
pub(crate) fn host_of(endpoint: &str) -> &str {
    endpoint.rsplit_once(':').map_or(endpoint, |(host, _)| host)
}

impl State {
    pub fn gateway(&self, id: GatewayId) -> Result<&Gateway> {
        self.gateways
            .iter()
            .find(|gateway| gateway.id == id)
            .ok_or_else(|| anyhow!("gateway missing"))
    }

    pub fn gateway_mut(&mut self, id: GatewayId) -> Result<&mut Gateway> {
        self.gateways
            .iter_mut()
            .find(|gateway| gateway.id == id)
            .ok_or_else(|| anyhow!("gateway missing"))
    }

    /// The secret that pays for a new log or join box on a gateway.
    /// A first gateway with no secret and no registration is a device
    /// that waits for a link (`NotLinked`), unless the profile started
    /// from a code there (`from_code`); any other gateway with no secret
    /// gives no access.
    pub fn enrollment(&self, id: GatewayId) -> Result<&Token> {
        let gateway = self.gateway(id)?;
        if let Some(enrollment) = &gateway.enrollment {
            return Ok(enrollment);
        }
        if gateway.registration.is_none()
            && self.first_gateway()?.id == id
            && !gateway.from_code
        {
            return Err(DeviceProblem::NotLinked.into());
        }
        Err(AccessProblem::NoAccess.into())
    }

    /// True when this profile has a self group.
    pub fn has_self(&self) -> bool {
        self.own.as_ref().is_some_and(|own| own.gid.is_some())
    }

    /// Another own device removed this one from the self group.
    pub fn removed(&self) -> bool {
        self.own.as_ref().is_some_and(|own| {
            own.devices
                .as_ref()
                .is_some_and(|list| !list.leaves().contains(&own.leaf))
        })
    }

    /// This device is in the list of the own devices of a self group.
    pub fn listed(&self) -> bool {
        self.own.as_ref().is_some_and(|own| {
            own.devices
                .as_ref()
                .is_some_and(|list| list.leaves().contains(&own.leaf))
        })
    }

    /// The gateway where a new self group is made: the lowest ID that
    /// has a registration or an enrollment. Once the group exists, its
    /// gateway is stored in `own.gateway` and never moves; the getter reads
    /// that.
    pub fn self_gateway(&self) -> Option<GatewayId> {
        self.gateways
            .iter()
            .filter(|gateway| {
                gateway.registration.is_some()
                    || gateway.enrollment.is_some()
            })
            .map(|gateway| gateway.id)
            .min()
    }

    /// Implicit creation is safe only with exactly one eligible server.
    pub fn creation_gateway(&self) -> Result<GatewayId> {
        let mut eligible = self
            .gateways
            .iter()
            .filter(|gateway| self.access(gateway.id).is_ok());
        let Some(first) = eligible.next() else {
            // Preserve the bootstrap device's typed NotLinked error.
            self.access(self.first_gateway()?.id)?;
            return Err(AccessProblem::NoAccess.into());
        };
        if eligible.next().is_some() {
            return Err(anyhow!(CHOOSE_SERVER_TEXT));
        }
        Ok(first.id)
    }

    /// The gateway of the self group (the stored one). With no self
    /// record it is the gateway where a group would be made, or the
    /// first gateway when no gateway gives access.
    pub fn self_group_gateway(&self) -> Result<&Gateway> {
        if let Some(own) = &self.own {
            return self.gateway(own.gateway);
        }
        match self.self_gateway() {
            Some(id) => self.gateway(id),
            None => self.first_gateway(),
        }
    }

    /// The gateway with the lowest ID.
    pub fn first_gateway(&self) -> Result<&Gateway> {
        self.gateways
            .iter()
            .min_by_key(|gateway| gateway.id)
            .ok_or_else(|| anyhow!("gateway missing"))
    }

    pub fn gateway_by_pin(&self, pin: &Token) -> Option<GatewayId> {
        self.gateways
            .iter()
            .find(|gateway| gateway.connection.pin == *pin)
            .map(|gateway| gateway.id)
    }

    /// Adds a gateway, or gives the ID of the known one with this pin.
    pub fn id_for_key(&self, key: ServerKey) -> Result<GatewayId> {
        self.gateways
            .iter()
            .find(|g| g.connection.pin.0 == key.0)
            .map(|g| g.id)
            .ok_or_else(|| anyhow!("server missing"))
    }
    pub fn add_gateway(
        &mut self,
        connection: ConnectionInfo,
    ) -> Result<GatewayId> {
        if let Some(id) = self.gateway_by_pin(&connection.pin) {
            return Ok(id);
        }
        let next = self
            .gateways
            .iter()
            .map(|g| u64::from(g.id) + 1)
            .max()
            .unwrap_or(0);
        let id = GatewayId::try_from(next)
            .map_err(|_| anyhow!("server slot limit reached"))?;
        self.gateways.push(Gateway::new(id, connection));
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Client;
    use im_wire::Fixed;

    fn connection(pin: u8) -> ConnectionInfo {
        ConnectionInfo {
            endpoint: format!("gw{pin}.test:7443"),
            pin: Fixed([pin; 32]),
        }
    }

    fn empty() -> State {
        State {
            gateways: Vec::new(),
            chats: Vec::new(),
            outbox: Vec::new(),
            last_chat: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
            own: None,
        }
    }

    #[test]
    fn a_v2_state_loads_into_one_gateway() {
        let secret = serde_json::to_value(Fixed([7u8; 32])).unwrap();
        let old = serde_json::json!({
            "connection": {
                "endpoint": "old.test:7443",
                "pin": serde_json::to_value(Fixed([1u8; 32])).unwrap(),
            },
            "enrollment": secret,
            "chats": [],
            "outbox": [],
        });
        let state: State = serde_json::from_value(old).unwrap();
        assert_eq!(state.gateways.len(), 1);
        let gateway = &state.gateways[0];
        assert_eq!(gateway.id, 0);
        assert_eq!(gateway.connection.endpoint, "old.test:7443");
        assert_eq!(gateway.connection.pin, Fixed([1; 32]));
        assert_eq!(gateway.enrollment, Some(Fixed([7; 32])));
        assert_eq!(gateway.name, "old.test");
        assert_eq!(gateway.batch, 50);
        let saved = serde_json::to_value(&state).unwrap();
        assert!(saved.get("gateways").is_some());
        assert!(saved.get("connection").is_none());
        assert!(saved.get("enrollment").is_none());
    }

    #[test]
    fn a_v2_chat_is_on_gateway_0() {
        let mut state = empty();
        let own = crate::group::MemberId(Fixed([1; 32]));
        let chat = super::super::state::Chat::new(
            own,
            super::super::state::Stage::Ready,
            0,
        )
        .unwrap();
        let mut value = serde_json::to_value(&chat).unwrap();
        let fields = value.as_object_mut().unwrap();
        fields.remove("gateway");
        fields.remove("paid");
        let old: super::super::state::Chat =
            serde_json::from_value(value).unwrap();
        assert_eq!(old.gateway, 0);
        assert!(!old.paid);
        state.chats.push(old);
    }

    #[test]
    fn a_known_pin_finds_its_gateway() {
        let mut state = empty();
        let first = state.add_gateway(connection(1)).unwrap();
        let again = state.add_gateway(connection(1)).unwrap();
        assert_eq!(first, again);
        assert_eq!(state.gateways.len(), 1);
        assert_eq!(state.gateway_by_pin(&Fixed([1; 32])), Some(first));
        assert_eq!(state.gateway_by_pin(&Fixed([2; 32])), None);
    }

    #[test]
    fn a_new_gateway_gets_the_next_id() {
        let mut state = empty();
        assert_eq!(state.add_gateway(connection(1)).unwrap(), 0);
        assert_eq!(state.add_gateway(connection(2)).unwrap(), 1);
        assert_eq!(state.add_gateway(connection(3)).unwrap(), 2);
        assert_eq!(state.gateway(1).unwrap().name, "gw2.test");
        assert!(state.gateway(9).is_err());
    }

    #[test]
    fn the_first_gateway_has_the_lowest_id() {
        let mut state = empty();
        assert!(state.first_gateway().is_err());
        state.add_gateway(connection(1)).unwrap();
        state.add_gateway(connection(2)).unwrap();
        state.gateways.reverse();
        assert_eq!(state.first_gateway().unwrap().id, 0);
    }

    #[test]
    fn the_self_gateway_is_the_lowest_one_with_access() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        state.add_gateway(connection(2)).unwrap();
        state.add_gateway(connection(3)).unwrap();
        assert_eq!(state.self_gateway(), None);
        assert_eq!(state.self_group_gateway().unwrap().id, 0);
        state.gateways[2].enrollment = Some(Fixed([9; 32]));
        assert_eq!(state.self_gateway(), Some(2));
        state.gateways[1].registration = Some(Fixed([8; 32]));
        assert_eq!(state.self_gateway(), Some(1));
        assert_eq!(state.self_group_gateway().unwrap().id, 1);
    }

    #[test]
    fn a_gateway_with_no_self_mark_loads_unmarked() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        let mut value = serde_json::to_value(&state).unwrap();
        value["gateways"][0]
            .as_object_mut()
            .unwrap()
            .remove("self_wanted");
        let back: State = serde_json::from_value(value).unwrap();
        assert!(!back.gateways[0].self_wanted);
    }

    #[test]
    fn a_gateway_with_no_code_mark_loads_unmarked() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        let mut value = serde_json::to_value(&state).unwrap();
        value["gateways"][0].as_object_mut().unwrap().remove("from_code");
        let back: State = serde_json::from_value(value).unwrap();
        assert!(!back.gateways[0].from_code);
    }

    #[test]
    fn a_pending_secret_is_saved_and_loaded() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        state.gateways[0].pending = Some(Fixed([5; 32]));
        let text = serde_json::to_string(&state).unwrap();
        let back: State = serde_json::from_str(&text).unwrap();
        assert_eq!(back.gateways[0].pending, Some(Fixed([5; 32])));
        assert!(back.gateways[0].registration.is_none());
    }

    #[test]
    fn a_state_with_no_pending_field_loads() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        let mut value = serde_json::to_value(&state).unwrap();
        let gateway = &mut value["gateways"][0];
        gateway.as_object_mut().unwrap().remove("pending");
        let back: State = serde_json::from_value(value).unwrap();
        assert_eq!(back.gateways[0].pending, None);
    }

    #[test]
    fn a_state_with_no_invite_fields_loads() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        state.gateways[0].rights.push(MakingRight {
            secret: Fixed([6; 32]),
            expires_at: 9,
            life: 5,
            stored: true,
            ask: None,
        });
        let text = serde_json::to_string(&state).unwrap();
        let back: State = serde_json::from_str(&text).unwrap();
        assert_eq!(back.gateways[0].rights[0].expires_at, 9);
        assert!(back.gateways[0].rights[0].stored);
        let mut value = serde_json::to_value(&state).unwrap();
        let gateway = value["gateways"][0].as_object_mut().unwrap();
        gateway.remove("invite");
        gateway.remove("rights");
        let back: State = serde_json::from_value(value).unwrap();
        assert!(back.gateways[0].invite.is_empty());
        assert!(back.gateways[0].rights.is_empty());
    }

    #[test]
    fn a_pending_secret_alone_is_no_profile() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        state.gateways[0].pending = Some(Fixed([5; 32]));
        assert!(state.unfinished().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let mut vault = crate::vault::Vault::create(
            &dir.path().join("p"),
            b"test password",
        )
        .unwrap();
        vault.transaction(|conn| state.save(conn)).unwrap();
        assert!(Client::connection(&vault).unwrap().is_none());
        state.gateways[0].registration = Some(Fixed([6; 32]));
        vault.transaction(|conn| state.save(conn)).unwrap();
        assert!(Client::connection(&vault).unwrap().is_some());
    }

    #[test]
    fn a_registration_on_another_gateway_is_a_profile() {
        let mut state = empty();
        state.add_gateway(connection(1)).unwrap();
        state.add_gateway(connection(2)).unwrap();
        assert!(state.unfinished().unwrap());
        state.gateways[1].registration = Some(Fixed([6; 32]));
        assert!(!state.unfinished().unwrap());
        state.gateways[1].registration = None;
        state.gateways[1].enrollment = Some(Fixed([7; 32]));
        assert!(!state.unfinished().unwrap());
    }
}
