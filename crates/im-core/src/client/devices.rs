//! The devices of one person. A new device joins the self group with
//! a link code, a sealed request, the SAS on both screens, and a
//! welcome from the primary.

use super::gateway::AccessProblem;
use super::gateway::Gateway;
use super::join::WELCOME_WAIT;
use super::state::*;
use super::sync::{member, valid_package, Given};
use super::tokens;
use super::Problem;
use super::{hash, state, transfer, Client, ConnectionInfo, Connector};
use crate::group::{AnswerRef, MemberId};
use crate::{
    chat_crypto::{
        self,
        self_group::{self, SelfOpened},
    },
    group::{
        contact::{NewerCode, UnsupportedCode},
        device::MAX_DEVICES,
        extension::valid_device_name,
        link_code::{
            new_reply_key, open_link_reply, open_link_request, sas,
            seal_link_reply, seal_link_request, ExpiredLink, LinkCode,
            LinkReply, LinkRequest, LINK_LIFETIME, LINK_REQUEST_VERSION,
        },
        load_signer, new_identity, DeviceEntry, SelfState,
    },
    mailbox::{Mailbox, ServiceError},
    vault::{Vault, WrongPassword},
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{Blob, Code, Fixed, Operation, Reply, Token, MAX_FETCH};
use std::collections::BTreeSet;
use tls_codec::Serialize as TlsSerialize;
use zeroize::Zeroizing;

/// The name of the first device in a new self group.
const FIRST_NAME: &str = "device 1";

/// Why a device link cannot go on. A person can act on each reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceProblem {
    WrongPassword,
    Limit,
    /// Only a new profile can join as a device.
    NotEmpty,
    Used,
    Expired,
    OtherService,
    Busy,
    /// This device has no enrollment secret: it waits for a link.
    NotLinked,
    /// Only the primary device makes link codes.
    NotPrimary,
    /// The link code is from a newer version.
    Newer,
    /// The link code is from an older version.
    Older,
    /// A device removes another device, never itself.
    RemoveSelf,
    /// This primary took the role from a removed primary and does not
    /// hold the root of each chat: it cannot bring a new device in, and
    /// its copy of the keys would have fewer chats.
    NoRoots,
    /// No copy of the keys came from the removed primary.
    NoCopy,
}

impl DeviceProblem {
    pub fn description(self) -> &'static str {
        match self {
            Self::WrongPassword => "Wrong profile password",
            Self::Limit => "You have the maximum number of devices",
            Self::NotEmpty => {
                "Only a new profile with no chats can join as a device"
            }
            Self::Used => "This link code was already used",
            Self::Expired => "This link code is expired; make a new code",
            Self::OtherService => {
                "Link code is for another endpoint or pin; \
                 both devices must use the same values"
            }
            Self::Busy => "A device link is in progress; try again later",
            Self::NotLinked => {
                "This device is not linked. Use a new link code."
            }
            Self::NotPrimary => "Link a new device on your primary device",
            Self::NoRoots => {
                "This device does not have the keys of all chats: they \
                 were on the removed primary"
            }
            Self::NoCopy => {
                "This device has no copy of the keys, so the recovery key \
                 cannot help here"
            }
            Self::RemoveSelf => {
                "A device cannot remove itself; \
                 remove it from another device"
            }
            Self::Newer => {
                "This code is from a newer version; update the app"
            }
            Self::Older => {
                "This code is from an older version; ask for a new code"
            }
        }
    }
}

impl std::fmt::Display for DeviceProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for DeviceProblem {}

/// One device of the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub name: String,
    /// This device.
    pub this: bool,
    pub primary: bool,
    /// Its leaf in the self group: what a removal names.
    pub leaf: MemberId,
    /// When it was linked, in unix seconds.
    pub added_at: u64,
}

/// The open link of the primary.
#[derive(Clone)]
pub struct LinkView {
    /// The code text, while the code waits for a request.
    pub code: Option<Zeroizing<String>>,
    /// The name and the SAS of a request that waits for a compare.
    pub request: Option<(String, String)>,
    pub expires_at: u64,
}

/// Reads a link code with the client clock. An old code is typed.
fn decode_link(text: &str) -> Result<LinkCode> {
    LinkCode::decode(text.trim(), now()?).map_err(|error| {
        if error.is::<ExpiredLink>() {
            DeviceProblem::Expired.into()
        } else if error.is::<NewerCode>() {
            DeviceProblem::Newer.into()
        } else if error.is::<UnsupportedCode>() {
            DeviceProblem::Older.into()
        } else {
            error
        }
    })
}

fn no_request() -> anyhow::Error {
    anyhow!("no link request")
}

fn link_code(
    state: &State,
    own: &OwnDevices,
    offer: &LinkOffer,
) -> Result<LinkCode> {
    let connection = &state.self_group_gateway()?.connection;
    Ok(LinkCode {
        endpoint: connection.endpoint.clone(),
        pin: connection.pin.clone(),
        join_box: offer.join_box.clone(),
        write: offer.write.clone(),
        secret: Zeroizing::new(offer.secret.0),
        expires_at: offer.expires_at,
        primary: own.leaf.clone(),
    })
}

/// The text of an open link code: sealed with the salt of the offer, so
/// that each view shows the same text.
fn offer_text(
    state: &State,
    own: &OwnDevices,
    offer: &LinkOffer,
) -> Result<Zeroizing<String>> {
    let code = link_code(state, own, offer)?;
    match &offer.salt {
        Some(salt) => code.encode_with_salt(&salt.0),
        None => code.encode(),
    }
}

/// The device views of a snapshot: the devices, the open link of the
/// primary, and the SAS of a new device while it waits.
pub(super) fn views(
    state: &State,
) -> Result<(Vec<DeviceView>, Option<LinkView>, Option<String>)> {
    let Some(own) = &state.own else {
        return Ok((Vec::new(), None, None));
    };
    let devices = own
        .devices
        .as_ref()
        .map(|list| {
            list.devices
                .iter()
                .map(|entry| DeviceView {
                    name: entry.name.clone(),
                    this: entry.leaf == own.leaf,
                    primary: entry.leaf == list.primary,
                    leaf: entry.leaf.clone(),
                    added_at: entry.added_at,
                })
                .collect()
        })
        .unwrap_or_default();
    let now = now()?;
    let link = match &own.offer {
        Some(offer) if offer.expires_at > now => Some(LinkView {
            code: match &offer.request {
                Some(_) => None,
                None => Some(offer_text(state, own, offer)?),
            },
            request: offer.request.as_ref().map(|waiting| {
                (waiting.name.clone(), waiting.sas.clone())
            }),
            expires_at: offer.expires_at,
        }),
        _ => None,
    };
    let link_sas = own.joining.as_ref().map(|join| join.sas.clone());
    Ok((devices, link, link_sas))
}

/// The shown name of the device that the last removal of this device
/// takes, from the device list.
fn removing_name(own: &OwnDevices) -> Option<(MemberId, String)> {
    let leaf = own.removing.last()?;
    let list = own.devices.as_ref()?;
    let entry = list.devices.iter().find(|entry| &entry.leaf == leaf)?;
    Some((leaf.clone(), entry.name.clone()))
}

/// The name of a lost removal while its device is still in the list:
/// a removal of the same device by the other device shows nothing.
pub(super) fn removal_lost(state: &State) -> Option<String> {
    let own = state.own.as_ref()?;
    let (leaf, name) = own.removal_lost.as_ref()?;
    let list = own.devices.as_ref()?;
    list.leaves().contains(leaf).then(|| name.clone())
}

/// A profile can join as a device if it has no chats and is in no
/// self group. A link that still waits for its welcome does not count.
fn may_join(state: &State) -> bool {
    state.chats.is_empty()
        && state
            .own
            .as_ref()
            .is_none_or(|own| own.gid.is_none() && own.devices.is_none())
}

/// The join box of a link that still waits.
fn waiting_box(state: &State) -> Option<&im_wire::LogId> {
    let joining = state.own.as_ref()?.joining.as_ref()?;
    Some(&joining.answer.join_box)
}

impl Client {
    /// The answer slot of a waiting link: the number of the post and
    /// the read token of this device.
    #[cfg(feature = "test-hooks")]
    pub fn link_answer(&self) -> Option<(u64, im_wire::Token)> {
        let own = self.state().ok()?.own.clone()?;
        let answer = own.joining?.answer;
        Some((answer.number, answer.read))
    }

    /// Makes a link code for a new device. The first call makes the
    /// self group with this device as its primary. A second call while
    /// the code is open gives the same code.
    pub fn link_device(&mut self, password: &[u8]) -> Result<String> {
        if let Err(error) = self.vault.check_password(password) {
            return Err(if error.is::<WrongPassword>() {
                DeviceProblem::WrongPassword.into()
            } else {
                error
            });
        }
        if let Some(own) = self.state()?.own.clone() {
            ensure!(
                own.gid.is_some() && own.pending.is_none(),
                DeviceProblem::Busy
            );
            let devices = own.devices.as_ref().ok_or_else(invalid)?;
            ensure!(
                devices.primary == own.leaf,
                DeviceProblem::NotPrimary
            );
            // the root of each chat signs the leaf of a new device
            ensure!(
                self.chats_without_root()? == 0,
                DeviceProblem::NoRoots
            );
            ensure!(
                devices.devices.len() < MAX_DEVICES,
                DeviceProblem::Limit
            );
            if let Some(offer) = &own.offer {
                if offer.expires_at > now()? {
                    ensure!(offer.request.is_none(), DeviceProblem::Busy);
                    let state = self.state()?;
                    let text = offer_text(&state, &own, offer)?;
                    return Ok(text.to_string());
                }
                self.close_offer()?;
            }
        } else {
            self.create_self()?;
        }
        let state = self.state()?;
        let own = state.own.clone().ok_or_else(invalid)?;
        let log = own.log.clone().ok_or_else(invalid)?;
        let manage = own.manage.clone().ok_or_else(invalid)?;
        let gateway = state.self_group_gateway()?.id;
        let Reply::JoinBox { join_box, write } = self
            .mailboxes
            .get(&state, gateway)?
            .request(Operation::CreateJoinBox {
                enrollment: tokens::box_payment(
                    &state, gateway, own.paid,
                )?,
                token: None,
                log: log.log.clone(),
                manage,
            })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        let offer = LinkOffer {
            join_box,
            write,
            secret: token()?,
            expires_at: now()? + LINK_LIFETIME,
            after: 0,
            request: None,
            salt: Some(Fixed(crate::vault::random_bytes::<16>()?)),
        };
        let text = offer_text(&state, &own, &offer)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let own = state.own.as_mut().ok_or_else(invalid)?;
            own.offer = Some(offer.clone());
            state.save(conn)
        })?;
        Ok(text.to_string())
    }

    /// The mailbox of the gateway of the self group (`State::home`): it
    /// holds the self group, the join box of a link, and the reply logs
    /// of a link.
    fn first_mailbox(&mut self) -> Result<&mut dyn Mailbox> {
        let state = self.state()?;
        let id = state.self_group_gateway()?.id;
        self.mailboxes.get(&state, id)
    }

    /// Makes the self group and its log, with this device as the one
    /// device and the primary.
    pub(super) fn create_self(&mut self) -> Result<()> {
        let state = self.state()?;
        // Before the log: a device that links makes no log.
        ensure!(state.own.is_none(), DeviceProblem::Busy);
        let gateway =
            state.self_gateway().ok_or(AccessProblem::NoAccess)?;
        let (log, manage, paid) =
            self.create_log(gateway, im_wire::LogKind::Chat)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            ensure!(state.own.is_none(), DeviceProblem::Busy);
            let (signer, credential, leaf) = new_identity(conn)?;
            let devices = SelfState {
                devices: vec![DeviceEntry {
                    leaf: leaf.clone(),
                    name: FIRST_NAME.to_owned(),
                    added_at: now()?,
                }],
                primary: leaf.clone(),
            };
            let gid = self_group::create_self(
                conn, &signer, credential, &devices,
            )?;
            state.own = Some(OwnDevices {
                gid: Some(gid),
                leaf,
                gateway,
                log: Some(log.clone()),
                manage: Some(manage.clone()),
                paid,
                cursor: 0,
                devices: Some(devices),
                offer: None,
                joining: None,
                pending: None,
                transfer: Vec::new(),
                arrivals: Vec::new(),
                outbox: Vec::new(),
                adopts: Vec::new(),
                waiting_data: Vec::new(),
                data_sent: true,
                gone_data: Vec::new(),
                history_asks: Vec::new(),
                history_out: Vec::new(),
                history_done: Vec::new(),
                history_in: None,
                history_asked: false,
                bindings: Vec::new(),
                leaves_sent: Vec::new(),
                removing: Vec::new(),
                sweep: Vec::new(),
                tokens_told: Vec::new(),
                rotation: None,
                returned: Vec::new(),
                tokens_unsent: false,
                tokens_seq: 0,
                skipped_tokens: None,
                self_refusals: 0,
                removal_lost: None,
            });
            state.save(conn)
        })
    }

    /// Closes the join box of the open code and forgets its secret. A
    /// failed close only leaves a box that no device reads.
    fn close_offer(&mut self) -> Result<()> {
        let Some(own) = self.state()?.own.clone() else {
            return Ok(());
        };
        if let (Some(offer), Some(log), Some(manage)) =
            (&own.offer, &own.log, &own.manage)
        {
            if let Ok(mailbox) = self.first_mailbox() {
                let _ = mailbox.request(Operation::CloseJoinBox {
                    log: log.log.clone(),
                    manage: manage.clone(),
                    join_box: offer.join_box.clone(),
                });
            }
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.offer = None;
            }
            state.save(conn)
        })
    }

    /// Posts a link request for a code of the first device, and gives
    /// the SAS to compare. Only a new profile can do this.
    pub fn join_device(
        &mut self,
        text: &str,
        name: &str,
    ) -> Result<String> {
        let state = self.state()?;
        ensure!(may_join(&state), DeviceProblem::NotEmpty);
        let code = decode_link(text)?;
        ensure!(
            code.endpoint == state.first_gateway()?.connection.endpoint
                && code.pin == state.first_gateway()?.connection.pin,
            DeviceProblem::OtherService
        );
        self.post_link_request(&code, name)
    }

    /// The service of a link code, for the mailbox of a profile that
    /// starts from this code.
    pub fn link_connection(text: &str) -> Result<ConnectionInfo> {
        let code = decode_link(text)?;
        Ok(ConnectionInfo { endpoint: code.endpoint, pin: code.pin })
    }

    /// Starts a new profile from a link code of the first device. The
    /// profile has no enrollment secret until the reply brings one.
    pub fn initialize_from_link(
        mut vault: Vault,
        connector: Box<dyn Connector>,
        text: &str,
        name: &str,
    ) -> Result<(Self, String)> {
        let code = decode_link(text)?;
        ensure!(
            !vault.transaction(state::has_foreign_records)?,
            "profile could not open"
        );
        vault.transaction(|conn| {
            let connection = ConnectionInfo {
                endpoint: code.endpoint.clone(),
                pin: code.pin.clone(),
            };
            State {
                gateways: vec![Gateway::new(0, connection)],
                chats: Vec::new(),
                outbox: Vec::new(),
                last_chat: None,
                code_warning: true,
                returning: Vec::new(),
                replaced_at: None,
                kept: Vec::new(),
                own: None,
            }
            .save(conn)
        })?;
        let mut client = Self::open(vault, connector)?;
        let shown = client.post_link_request(&code, name)?;
        Ok((client, shown))
    }

    /// The part of a join that both entries share: a self identity,
    /// the sealed request in the join box, and the waiting state.
    fn post_link_request(
        &mut self,
        code: &LinkCode,
        name: &str,
    ) -> Result<String> {
        let state = self.state()?;
        ensure!(
            waiting_box(&state) != Some(&code.join_box),
            DeviceProblem::Busy
        );
        let name = name.trim();
        ensure!(valid_device_name(name), "invalid device name");
        let (leaf, package) = self.vault.transaction(|conn| {
            let (signer, credential, leaf) = new_identity(conn)?;
            let package =
                self_group::self_key_package(conn, &signer, credential)?
                    .tls_serialize_detached()?;
            Ok((leaf, package))
        })?;
        let (reply_private, reply_key) = new_reply_key()?;
        let request = seal_link_request(
            &code.secret,
            &LinkRequest {
                version: LINK_REQUEST_VERSION,
                key_package: package,
                name: name.to_owned(),
                reply_key: reply_key.clone(),
            },
        )?;
        let gateway = state.first_gateway()?.id;
        self.need_answers(&state, gateway)?;
        let previous = state.own.clone();
        let shown = sas(&code.secret, &code.primary, &leaf, &reply_key);
        // The read token and the request are saved before the first
        // post, so that a post sent again has the same bytes and the
        // same hash.
        let read = super::new_read()?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            ensure!(may_join(&state), DeviceProblem::NotEmpty);
            // A new code replaces a link that still waits: its leaf is
            // in no group, and a late welcome for it opens nothing.
            state.own = Some(OwnDevices {
                gid: None,
                leaf: leaf.clone(),
                gateway: state.first_gateway()?.id,
                log: None,
                manage: None,
                paid: false,
                cursor: 0,
                devices: None,
                offer: None,
                joining: Some(LinkJoin {
                    answer: AnswerRef {
                        join_box: code.join_box.clone(),
                        number: 0,
                        read: read.clone(),
                    },
                    write: code.write.clone(),
                    request: Blob::new(request.clone())?,
                    primary: code.primary.clone(),
                    sas: shown.clone(),
                    secret: Fixed(*code.secret),
                    reply_private: reply_private.clone(),
                    expires_at: code.expires_at,
                }),
                pending: None,
                transfer: Vec::new(),
                arrivals: Vec::new(),
                outbox: Vec::new(),
                adopts: Vec::new(),
                waiting_data: Vec::new(),
                data_sent: true,
                gone_data: Vec::new(),
                history_asks: Vec::new(),
                history_out: Vec::new(),
                history_done: Vec::new(),
                history_in: None,
                history_asked: false,
                bindings: Vec::new(),
                leaves_sent: Vec::new(),
                removing: Vec::new(),
                sweep: Vec::new(),
                tokens_told: Vec::new(),
                rotation: None,
                returned: Vec::new(),
                tokens_unsent: false,
                tokens_seq: 0,
                skipped_tokens: None,
                self_refusals: 0,
                removal_lost: None,
            });
            state.save(conn)
        })?;
        if let Err(error) = self.post_link() {
            // Only a refusal that stored nothing ends the attempt (an
            // answer of the server, or a final `closed`): the state is
            // as before this call. A lost reply or a broken connection
            // leaves the attempt, with its request and read token,
            // because the server may have the post: the next sync posts
            // the same bytes and the same hash, and gets the first
            // number.
            let refused = error.is::<ServiceError>()
                || self
                    .state()?
                    .own
                    .clone()
                    .and_then(|own| own.joining)
                    .is_none();
            if refused {
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    state.own = previous;
                    state.save(conn)
                })?;
            }
            return Err(error);
        }
        Ok(shown)
    }

    /// Posts the saved request of a new device. The number of the post
    /// goes in the answer slot. `Closed` is `Used`; `Closed` and
    /// `Unauthorized` end the attempt.
    fn post_link(&mut self) -> Result<()> {
        let state = self.state()?;
        let Some(joining) =
            state.own.as_ref().and_then(|own| own.joining.as_ref())
        else {
            return Ok(());
        };
        if joining.answer.number != 0 {
            return Ok(());
        }
        let gateway = state.first_gateway()?.id;
        self.need_answers(&state, gateway)?;
        let posted = self.mailboxes.get(&state, gateway)?.request(
            Operation::PostJoin {
                join_box: joining.answer.join_box.clone(),
                write: joining.write.clone(),
                answer_hash: super::hash(&joining.answer.read),
                request: joining.request.clone(),
            },
        );
        match posted {
            Ok(Reply::Posted { number }) => {
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    if let Some(join) = state
                        .own
                        .as_mut()
                        .and_then(|own| own.joining.as_mut())
                    {
                        join.answer.number = number;
                    }
                    state.save(conn)
                })
            }
            Ok(_) => Err(anyhow!("unexpected service response")),
            Err(error) => {
                let code = error
                    .downcast_ref::<ServiceError>()
                    .map(|ServiceError(code)| *code);
                if !matches!(code, Some(Code::Closed | Code::Unauthorized))
                {
                    return Err(error);
                }
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    if let Some(own) = state.own.as_mut() {
                        own.joining = None;
                    }
                    state.save(conn)
                })?;
                Err(if code == Some(Code::Closed) {
                    DeviceProblem::Used.into()
                } else {
                    error
                })
            }
        }
    }

    /// The person compared the SAS. On a match the primary commits the
    /// new device; the welcome goes after the log accepts the commit.
    pub fn confirm_link(&mut self, accept: bool) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            // The home gateway goes first in the grant. A gateway with no
            // secret gives a new device nothing, so it stays out.
            let first = state.self_group_gateway()?.id;
            let can_pay = state.access(first).is_ok();
            let mut held: Vec<&Gateway> = state
                .gateways
                .iter()
                .filter(|gateway| {
                    gateway.id == first
                        || gateway.registration.is_some()
                        || gateway.enrollment.is_some()
                })
                .collect();
            held.sort_by_key(|gateway| gateway.id);
            let gateways: Vec<_> =
                held.into_iter().map(transfer::grant_of).collect();
            let own = state.own.as_mut().ok_or_else(no_request)?;
            let offer = own.offer.clone().ok_or_else(no_request)?;
            let waiting = offer.request.clone().ok_or_else(no_request)?;
            if !accept {
                own.offer = None;
                return state.save(conn);
            }
            // A reject needs no secret: only an accept does.
            ensure!(can_pay, DeviceProblem::NotLinked);
            ensure!(own.pending.is_none(), DeviceProblem::Busy);
            ensure!(offer.expires_at > now()?, DeviceProblem::Expired);
            let gid = own.gid.clone().ok_or_else(invalid)?;
            let log = own.log.clone().ok_or_else(invalid)?;
            let mut new = own.devices.clone().ok_or_else(invalid)?;
            ensure!(new.devices.len() < MAX_DEVICES, DeviceProblem::Limit);
            new.devices.push(DeviceEntry {
                leaf: waiting.leaf.clone(),
                name: waiting.name.clone(),
                added_at: now()?,
            });
            let package = valid_package(waiting.package.data())?;
            let signer = load_signer(conn, &own.leaf)?;
            let (commit, welcome) = self_group::add_self_device(
                conn, &gid, &signer, package, &new,
            )?;
            let reply = seal_link_reply(
                &offer.secret.0,
                &LinkReply { log, gateways, welcome },
                &waiting.reply_key,
                &waiting.leaf,
            )?;
            let slot = Target::Answer {
                join_box: offer.join_box.clone(),
                number: waiting.number,
            };
            own.offer = None;
            own.pending = Some(PendingCommit {
                commit: Blob::new(commit)?,
                seq: None,
                welcome: Some(Blob::new(reply)?),
                replies: vec![slot],
                access: Vec::new(),
                close: Vec::new(),
                user: true,
                rotated: false,
                exclude: Vec::new(),
                leaving: None,
                device: None,
                rekey: None,
                returned: None,
                title: None,
            });
            state.save(conn)
        })
    }

    /// Removes another own device, also the primary, after the profile
    /// password: a commit in the self group now; the chats follow.
    pub fn remove_device(
        &mut self,
        leaf: &MemberId,
        password: &[u8],
    ) -> Result<()> {
        self.vault
            .check_password(password)
            .map_err(|_| DeviceProblem::WrongPassword)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let own = state.own.as_mut().ok_or_else(invalid)?;
            ensure!(own.leaf != *leaf, DeviceProblem::RemoveSelf);
            ensure!(own.pending.is_none(), DeviceProblem::Busy);
            let list = own.devices.as_ref().ok_or_else(invalid)?;
            ensure!(list.leaves().contains(leaf), invalid());
            let gid = own.gid.clone().ok_or_else(invalid)?;
            let signer = load_signer(conn, &own.leaf)?;
            let commit =
                self_group::remove_self_device(conn, &gid, &signer, leaf)?;
            own.removing.push(leaf.clone());
            own.sweep = state
                .chats
                .iter()
                .filter_map(|chat| chat.group.clone())
                .collect();
            let own = state.own.as_mut().ok_or_else(invalid)?;
            // a device with the manage token takes the self log tokens
            // from the removed device; a device with none cannot
            own.rotation = match own.manage.clone() {
                Some(old_manage) => Some(Rotation {
                    write: token()?,
                    manage: token()?,
                    old_manage,
                }),
                None => None,
            };
            own.pending = Some(PendingCommit {
                commit: Blob::new(commit)?,
                seq: None,
                welcome: None,
                replies: Vec::new(),
                access: Vec::new(),
                close: Vec::new(),
                user: true,
                rotated: false,
                exclude: Vec::new(),
                leaving: None,
                device: None,
                rekey: None,
                returned: None,
                title: None,
            });
            state.save(conn)
        })
    }

    /// Tells the own leaves, and after a removal takes from each chat
    /// each leaf of the own root that no staying own device named: the
    /// leaves of the removed device, and old leaves with no owner. It
    /// starts when the self group commit is in.
    fn sweep_removed(&mut self) -> Result<()> {
        #[cfg(feature = "test-hooks")]
        let tell = !self.hold_leaves;
        #[cfg(not(feature = "test-hooks"))]
        let tell = true;
        #[cfg(feature = "test-hooks")]
        let give = !self.hold_tokens;
        #[cfg(not(feature = "test-hooks"))]
        let give = true;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if tell {
                transfer::tell_leaves(&mut state)?;
            }
            if give {
                give_tokens(&mut state);
            }
            super::backup_state::follow_devices(conn, &mut state)?;
            let Some(own) = state.own.clone() else {
                return state.save(conn);
            };
            if own.pending.is_some() || own.sweep.is_empty() {
                return state.save(conn);
            }
            // a removal whose commit was refused or lost left the device
            // in the list: nothing of it goes from the chats
            let listed = own
                .devices
                .as_ref()
                .map(SelfState::leaves)
                .unwrap_or_default();
            if let Some(own) = state.own.as_mut() {
                own.removing.retain(|leaf| !listed.contains(leaf));
                if own.removing.is_empty() {
                    own.sweep.clear();
                    return state.save(conn);
                }
            }
            let own = state.own.clone().ok_or_else(invalid)?;
            let staying = staying(&own);
            let mut left = Vec::new();
            for gid in &own.sweep {
                let Some(index) = state
                    .chats
                    .iter()
                    .position(|chat| chat.group.as_ref() == Some(gid))
                else {
                    continue;
                };
                let chat = &mut state.chats[index];
                // a saved rotation goes to the service first: a new one
                // in its place could lose its tokens
                if chat.pending_commit.is_some() || chat.rotation.is_some()
                {
                    left.push(gid.clone());
                    continue;
                }
                let gone = unnamed_leaves(conn, &own, &staying, chat)?;
                if gone.is_empty() {
                    continue;
                }
                // a start that fails here fails each time (no network
                // runs yet): the chat goes from the list, so that the
                // device does not poll for ever
                if remove_leaves(conn, chat, gone).is_ok() {
                    left.push(gid.clone());
                }
            }
            if let Some(own) = state.own.as_mut() {
                own.sweep = left;
            }
            state.save(conn)
        })
    }

    /// The self group part of sync. A new device waits for its
    /// welcome; the primary reads its link box, appends its commit,
    /// reads the self log, and sends the welcome.
    pub(super) fn sync_self(&mut self) -> Result<()> {
        if self.state()?.own.clone().is_none() {
            return Ok(());
        }
        self.await_link_welcome()?;
        self.read_offer()?;
        #[cfg(feature = "test-hooks")]
        let rotating = self
            .state()?
            .own
            .as_ref()
            .is_some_and(|own| own.rotation.is_some());
        self.rotate_self()?;
        #[cfg(feature = "test-hooks")]
        if self.stop_after_self_rotation && rotating {
            return Err(anyhow!("stopped after the self rotation"));
        }
        self.append_self_commit()?;
        self.read_self_log()?;
        self.sweep_removed()?;
        self.send_link_welcome()?;
        self.advance_transfers()?;
        self.advance_adopts()?;
        self.flush_self()
    }

    fn await_link_welcome(&mut self) -> Result<()> {
        let Some(joining) =
            self.state()?.own.clone().and_then(|own| own.joining)
        else {
            return Ok(());
        };
        // No number: the post is not stored yet. Post it again.
        if joining.answer.number == 0 {
            self.post_link()?;
            return Ok(());
        }
        let state = self.state()?;
        let gateway = state.first_gateway()?.id;
        self.need_answers(&state, gateway)?;
        let fetched = self.mailboxes.get(&state, gateway)?.request(
            Operation::FetchAnswer {
                join_box: joining.answer.join_box.clone(),
                number: joining.answer.number,
                read: joining.answer.read.clone(),
            },
        );
        // An unknown number or a wrong token gets `unauthorized`: the
        // server dropped the request, so no reply will come. The
        // expiry below ends the wait.
        let records: Vec<Blob> = match fetched {
            Ok(Reply::Answer { answer }) => answer.into_iter().collect(),
            Ok(_) => return Err(anyhow!("unexpected service response")),
            Err(error)
                if matches!(
                    error.downcast_ref::<ServiceError>(),
                    Some(ServiceError(Code::Unauthorized))
                ) =>
            {
                Vec::new()
            }
            Err(error) => return Err(error),
        };
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            // A profile with chats is not new any more: it must not
            // join, or its chats would keep a root of their own.
            if !state.chats.is_empty() {
                if let Some(own) = state.own.as_mut() {
                    own.joining = None;
                }
                return state.save(conn);
            }
            let first_pin = state.first_gateway()?.connection.pin.clone();
            let own = state.own.as_mut().ok_or_else(invalid)?;
            for payload in &records {
                let Ok(reply) = open_link_reply(
                    &joining.secret.0,
                    payload.data(),
                    &joining.reply_private,
                    &own.leaf,
                ) else {
                    continue;
                };
                // The first entry is the gateway of the code. A reply
                // whose first grant cannot be right gives this device no
                // secret, so another reply may come.
                if reply.gateways[0].pin != first_pin
                    || !transfer::grant_ok(&reply.gateways[0])
                {
                    continue;
                }
                let Ok((gid, devices)) = self_group::join_self(
                    conn,
                    &reply.welcome,
                    &own.leaf,
                    &joining.primary,
                ) else {
                    continue;
                };
                own.gid = Some(gid);
                own.devices = Some(devices);
                own.log = Some(reply.log);
                own.cursor = 0;
                own.joining = None;
                for grant in &reply.gateways {
                    // A grant that cannot be right leaves the gateway out.
                    let _ = transfer::take_grant(&mut state, grant);
                }
                return state.save(conn);
            }
            // The primary can answer until the code expires. After one
            // more day, this profile is new again.
            if joining.expires_at + WELCOME_WAIT <= now()? {
                state.own = None;
                return state.save(conn);
            }
            Ok(())
        })
    }

    /// The primary takes the first request that opens with the secret
    /// of the code, and closes the box. An expired code closes too.
    fn read_offer(&mut self) -> Result<()> {
        let Some(own) = self.state()?.own.clone() else {
            return Ok(());
        };
        let (Some(offer), Some(log), Some(manage)) =
            (own.offer.clone(), own.log.clone(), own.manage.clone())
        else {
            return Ok(());
        };
        if offer.expires_at <= now()? {
            return self.close_offer();
        }
        if offer.request.is_some() {
            return Ok(());
        }
        loop {
            let after = self
                .state()?
                .own
                .clone()
                .and_then(|own| own.offer)
                .map_or(offer.after, |offer| offer.after);
            let fetched =
                self.first_mailbox()?.request(Operation::FetchJoins {
                    log: log.log.clone(),
                    manage: manage.clone(),
                    join_box: offer.join_box.clone(),
                    after,
                });
            // another device rotated the tokens: this pass skips the
            // box, the self log gives the new ones for the next pass
            if fetched.as_ref().is_err_and(unauthorized) {
                return Ok(());
            }
            let Reply::Joins { requests } = fetched? else {
                return Err(anyhow!("unexpected service response"));
            };
            let found = self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let own = state.own.as_mut().ok_or_else(invalid)?;
                let primary = own.leaf.clone();
                let known = own.devices.as_ref().map(SelfState::leaves);
                let Some(offer) = own.offer.as_mut() else {
                    return Ok(false);
                };
                let mut found = false;
                for entry in &requests {
                    offer.after = offer.after.max(entry.number);
                    let Some((request, leaf)) = open_link_request(
                        &offer.secret.0,
                        entry.request.data(),
                    )
                    .ok()
                    .and_then(|request| {
                        let package = valid_package(&request.key_package)
                            .ok()
                            .filter(self_group::self_package)?;
                        let leaf = member(
                            package.leaf_node().signature_key().as_slice(),
                        )
                        .ok()?;
                        Some((request, leaf))
                    }) else {
                        continue;
                    };
                    if known
                        .as_ref()
                        .is_some_and(|known| known.contains(&leaf))
                    {
                        continue;
                    }
                    offer.request = Some(LinkWaiting {
                        number: entry.number,
                        package: Blob::new(request.key_package)?,
                        name: request.name,
                        sas: sas(
                            &offer.secret.0,
                            &primary,
                            &leaf,
                            &request.reply_key,
                        ),
                        reply_key: request.reply_key.clone(),
                        leaf,
                    });
                    // The code is not shown again: drop its salt.
                    offer.salt = None;
                    found = true;
                    break;
                }
                state.save(conn)?;
                Ok(found)
            })?;
            if found {
                // A failed close only leaves requests that nobody reads.
                if let Ok(mailbox) = self.first_mailbox() {
                    let _ = mailbox.request(Operation::CloseJoinBox {
                        log: log.log.clone(),
                        manage: manage.clone(),
                        join_box: offer.join_box.clone(),
                    });
                }
                return Ok(());
            }
            if requests.len() < MAX_FETCH as usize {
                return Ok(());
            }
        }
    }

    /// Sets the new self log tokens of a removal on the service, before
    /// its commit goes. The old manage token goes first; a refusal tries
    /// the new one, which a lost reply set. When the service refuses
    /// both, another device rotated first: the commit of this device
    /// goes, and the tokens come from the other removal.
    fn rotate_self(&mut self) -> Result<()> {
        let Some(own) = self.state()?.own.clone() else {
            return Ok(());
        };
        let (Some(rotation), Some(pending), Some(log), Some(gid)) =
            (own.rotation, own.pending, own.log, own.gid)
        else {
            return Ok(());
        };
        if pending.seq.is_some() {
            return Ok(());
        }
        let operation = |manage: &Token| Operation::RotateTokens {
            log: log.log.clone(),
            manage: manage.clone(),
            read_hash: hash(&log.read),
            write_hash: hash(&rotation.write),
            manage_hash: hash(&rotation.manage),
        };
        let mailbox = self.first_mailbox()?;
        if let Err(first) =
            mailbox.request(operation(&rotation.old_manage))
        {
            if let Err(second) =
                mailbox.request(operation(&rotation.manage))
            {
                // only a refused manage token: a busy service is not
                // the rotation of another device
                let refused =
                    unauthorized(&first) && unauthorized(&second);
                if !refused {
                    return Err(second);
                }
                return self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    chat_crypto::clear_pending(conn, &gid)?;
                    // the device stays in the list, so the sweep
                    // drops it from `removing`, as after a lost commit
                    if let Some(own) = state.own.as_mut() {
                        own.pending = None;
                        own.rotation = None;
                        own.removal_lost = removing_name(own);
                    }
                    state.save(conn)
                });
            }
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            transfer::took_tokens(
                &mut state,
                rotation.write.clone(),
                rotation.manage.clone(),
            );
            if let Some(own) = state.own.as_mut() {
                own.rotation = None;
                // each tokens record before this one is older, also
                // when the service refuses the commit
                own.tokens_unsent = true;
                own.skipped_tokens = None;
                // the record waits for the merge of the commit: only
                // the staying devices can open it
                own.outbox.push(transfer::SelfApp::Tokens {
                    version: transfer::EVENT_VERSION,
                    write: rotation.write.clone(),
                    manage: rotation.manage.clone(),
                });
            }
            state.save(conn)
        })
    }

    fn append_self_commit(&mut self) -> Result<()> {
        let Some(own) = self.state()?.own.clone() else {
            return Ok(());
        };
        let Some(pending) = own.pending.clone() else {
            return Ok(());
        };
        if pending.seq.is_some() {
            return Ok(());
        }
        let log = own.log.clone().ok_or_else(invalid)?;
        let gid = own.gid.clone().ok_or_else(invalid)?;
        let appended = self.first_mailbox()?.request(Operation::Append {
            log: log.log,
            write: log.write,
            record: pending.commit.clone(),
            record_hash: None,
        });
        match appended {
            Ok(Reply::Appended { seq }) => {
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    let own = state.own.as_mut().ok_or_else(invalid)?;
                    if let Some(pending) = own.pending.as_mut() {
                        pending.seq = Some(seq);
                    }
                    state.save(conn)
                })
            }
            Ok(_) => Err(anyhow!("unexpected service response")),
            Err(error) => {
                // A refusal that a retry cannot change drops the commit,
                // so that the group stays in its epoch.
                let refused = error
                    .downcast_ref::<ServiceError>()
                    .is_some_and(|ServiceError(code)| {
                        !matches!(code, Code::Unavailable | Code::Quota)
                    });
                if refused {
                    self.vault.transaction(|conn| {
                        let mut state = State::load(conn)?;
                        chat_crypto::clear_pending(conn, &gid)?;
                        if let Some(own) = state.own.as_mut() {
                            own.pending = None;
                        }
                        state.save(conn)
                    })?;
                }
                Err(error)
            }
        }
    }

    /// Reads the self log. The echo of the own commit merges it; the
    /// echo never goes to MLS, because it is already the own epoch.
    fn read_self_log(&mut self) -> Result<()> {
        loop {
            let Some(own) = self.state()?.own.clone() else {
                return Ok(());
            };
            let (Some(gid), Some(log)) =
                (own.gid.clone(), own.log.clone())
            else {
                return Ok(());
            };
            let Reply::Records { records, .. } =
                self.first_mailbox()?.request(Operation::Fetch {
                    log: log.log,
                    read: log.read,
                    after: own.cursor,
                    limit: MAX_FETCH,
                })?
            else {
                return Err(anyhow!("unexpected service response"));
            };
            // a refused self append after this read may count
            self.self_read = true;
            let count = records.len();
            #[cfg(feature = "test-hooks")]
            let hold = self.hold_returns;
            #[cfg(not(feature = "test-hooks"))]
            let hold = false;
            let taken = self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let own = state.own.as_mut().ok_or_else(invalid)?;
                let mut joined = Vec::new();
                let mut events = Vec::new();
                for record in &records {
                    own.cursor = own.cursor.max(record.seq);
                    let echo = own
                        .pending
                        .as_ref()
                        .is_some_and(|p| p.seq == Some(record.seq));
                    if echo {
                        if chat_crypto::pending_commit(conn, &gid)? {
                            chat_crypto::merge_pending(conn, &gid)?;
                            let old = own
                                .devices
                                .as_ref()
                                .map(SelfState::leaves)
                                .unwrap_or_default();
                            let new = self_group::stored_self(conn, &gid)?;
                            joined.extend(
                                new.leaves().difference(&old).cloned(),
                            );
                            own.devices = Some(new);
                            // a new list of devices: tell the leaves again
                            own.leaves_sent.clear();
                        }
                        continue;
                    }
                    let Some(payload) = &record.payload else { continue };
                    // A record that does not open is skipped, so that it
                    // cannot stop the records after it.
                    match self_group::open_self(conn, &gid, payload.data())
                    {
                        Ok(SelfOpened::Commit(new)) => {
                            own.devices = Some(new);
                            own.leaves_sent.clear();
                        }
                        Ok(SelfOpened::Event(bytes, from)) => {
                            let bytes = Zeroizing::new(bytes);
                            events.push((bytes, from, record.seq));
                        }
                        Err(_) => {}
                    }
                }
                transfer::start(&mut state, &joined);
                let mut taken = 0;
                for (bytes, from, seq) in &events {
                    // a test counts the `lost` records, and can hold them
                    if cfg!(feature = "test-hooks")
                        && transfer::takes_lost(&state, bytes, from)
                    {
                        taken += 1;
                        if hold {
                            continue;
                        }
                    }
                    transfer::receive(
                        conn, &mut state, bytes, from, *seq,
                    )?;
                }
                super::own_data::apply_waiting(&mut state);
                state.save(conn)?;
                Ok(taken)
            })?;
            #[cfg(feature = "test-hooks")]
            {
                self.lost_taken += taken;
            }
            #[cfg(not(feature = "test-hooks"))]
            let _ = taken;
            if count < MAX_FETCH as usize {
                return Ok(());
            }
        }
    }

    /// After the own commit merged, gives the welcome to the new
    /// device. A stop repeats only this step.
    fn send_link_welcome(&mut self) -> Result<()> {
        let Some(own) = self.state()?.own.clone() else {
            return Ok(());
        };
        let (Some(pending), Some(gid)) = (own.pending, own.gid) else {
            return Ok(());
        };
        if pending.seq.is_none()
            || self.vault.transaction(|conn| {
                chat_crypto::pending_commit(conn, &gid)
            })?
        {
            return Ok(());
        }
        if let Some(welcome) = &pending.welcome {
            for reply in &pending.replies {
                // A link from before the answer slots has a reply log
                // that no device reads: its welcome has no place.
                let Target::Answer { join_box, number } = reply else {
                    continue;
                };
                let (Some(log), Some(manage)) = (&own.log, &own.manage)
                else {
                    continue;
                };
                let state = self.state()?;
                let gateway = state.self_group_gateway()?.id;
                let given = self.give_answer(
                    &state, gateway, &log.log, manage, join_box, *number,
                    welcome,
                )?;
                match given {
                    Given::Done | Given::Final(_) => {}
                    Given::Retry(error) => return Err(error),
                    Given::Upgrade => {
                        // The welcome cannot go: end the commit step, so
                        // that sync does not fail for ever.
                        self.vault.transaction(|conn| {
                            let mut state = State::load(conn)?;
                            if let Some(own) = state.own.as_mut() {
                                own.pending = None;
                            }
                            state.save(conn)
                        })?;
                        return Err(super::ClientProblem(
                            Problem::Upgrade,
                        )
                        .into());
                    }
                }
            }
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.pending = None;
            }
            state.save(conn)
        })
    }
}

/// The listed own devices that this device does not remove.
fn staying(own: &OwnDevices) -> BTreeSet<MemberId> {
    own.devices
        .as_ref()
        .map(SelfState::leaves)
        .unwrap_or_default()
        .into_iter()
        .filter(|leaf| !own.removing.contains(leaf))
        .collect()
}

/// The leaves of the own root in a chat that no `staying` own device
/// named: the sweep of a removal takes them from the chat.
fn unnamed_leaves(
    conn: &rusqlite::Connection,
    own: &OwnDevices,
    staying: &BTreeSet<MemberId>,
    chat: &Chat,
) -> Result<Vec<MemberId>> {
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let named: BTreeSet<&MemberId> = own
        .bindings
        .iter()
        .filter(|b| b.gid == gid && staying.contains(&b.device))
        .map(|b| &b.leaf)
        .collect();
    Ok(chat_crypto::leaf_map(conn, &gid)?
        .into_iter()
        .filter(|(leaf, root)| {
            *root == chat.own
                && leaf != chat.own_leaf()
                && !named.contains(leaf)
        })
        .map(|(leaf, _)| leaf)
        .collect())
}

/// The leaves of a chat that get no tokens: each leaf that a removed
/// own device named, and while the sweep of a removal waits in the
/// chat, each leaf that it takes. Until the removal commit merges,
/// such a leaf stays in the tree; an access record to it would give
/// the new tokens of a rotation to the removed device.
pub(super) fn removed_leaves(
    conn: &rusqlite::Connection,
    own: Option<&OwnDevices>,
    chat: &Chat,
) -> Result<BTreeSet<MemberId>> {
    let Some(own) = own else {
        return Ok(BTreeSet::new());
    };
    let Some(gid) = chat.group.as_ref() else {
        return Ok(BTreeSet::new());
    };
    let listed = own.devices.as_ref().map(SelfState::leaves);
    let mut removed: BTreeSet<MemberId> = own
        .bindings
        .iter()
        .filter(|b| {
            b.gid == *gid
                && (own.removing.contains(&b.device)
                    || listed
                        .as_ref()
                        .is_some_and(|list| !list.contains(&b.device)))
        })
        .map(|b| b.leaf.clone())
        .collect();
    if !own.removing.is_empty() && own.sweep.contains(gid) {
        removed.extend(unnamed_leaves(conn, own, &staying(own), chat)?);
    }
    Ok(removed)
}

/// Starts a commit that takes the `gone` leaves of the own root from a
/// chat: by the group rules in a group, as a device change in a direct
/// chat. In a group where the own person holds the manage token, the
/// removed device held it too: the commit then rotates the write and
/// manage tokens, so that the service refuses the old ones before the
/// append, with no other member online. A person with the write token
/// but no manage token cannot rotate: its removed device keeps the
/// write token until a device of an owner rotates after the commit.
fn remove_leaves(
    conn: &rusqlite::Connection,
    chat: &mut Chat,
    gone: Vec<MemberId>,
) -> Result<()> {
    if chat.kind == crate::group::GroupKind::Group {
        let manager = chat
            .group_state
            .as_ref()
            .is_some_and(|group| group.holds_manage(&chat.own));
        let rotation = match (manager, chat.manage.clone()) {
            (true, Some(old_manage)) => Some(Rotation {
                write: token()?,
                manage: token()?,
                old_manage,
            }),
            _ => None,
        };
        let plan = chat_crypto::Plan {
            adds: Vec::new(),
            removes: Vec::new(),
            remove_leaves: gone,
            state: None,
            own_name: None,
        };
        super::group::start_commit(
            conn,
            chat,
            plan,
            Vec::new(),
            Vec::new(),
            false,
        )?;
        // The commit holds no token, so it is saved with the rotation;
        // a stop between the steps loses nothing. After the merge each
        // member that holds a token gets the new ones.
        if rotation.is_some() {
            chat.rotation = rotation;
            if let Some(pending) = chat.pending_commit.as_mut() {
                pending.rotated = true;
            }
        }
        return Ok(());
    }
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let peer = chat.peer.clone().ok_or_else(invalid)?;
    let signer = load_signer(conn, chat.own_leaf())?;
    let (commit, _) = chat_crypto::change_devices(
        conn,
        &gid,
        &signer,
        &chat.own.0,
        &peer.0,
        &[],
        &gone,
    )?;
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit)?,
        seq: None,
        welcome: None,
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(Vec::new()),
        device: None,
        rekey: None,
        returned: None,
        title: None,
    });
    Ok(())
}

/// The service refused the token of a request.
pub(super) fn unauthorized(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Unauthorized))
    )
}

/// The primary gives the write and manage tokens of the self log to
/// each listed own device once. It waits for a settled epoch: no self
/// commit is pending, so each listed device can read the record.
fn give_tokens(state: &mut State) {
    let Some(own) = state.own.as_mut() else { return };
    let (Some(list), Some(log), Some(manage)) =
        (own.devices.as_ref(), own.log.as_ref(), own.manage.as_ref())
    else {
        return;
    };
    if list.primary != own.leaf || own.pending.is_some() {
        return;
    }
    let listed = list.leaves();
    let missing = listed
        .iter()
        .any(|leaf| *leaf != own.leaf && !own.tokens_told.contains(leaf));
    if !missing {
        return;
    }
    own.outbox.push(transfer::SelfApp::Tokens {
        version: transfer::EVENT_VERSION,
        write: log.write.clone(),
        manage: manage.clone(),
    });
    own.tokens_told = listed.into_iter().collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::LogRef;

    fn id(byte: u8) -> MemberId {
        MemberId(Fixed([byte; 32]))
    }

    /// A primary with one more device, its self log and manage token.
    fn two_devices() -> State {
        let primary = id(1);
        let mut state = transfer::tests::primary_state(&primary);
        let own = state.own.as_mut().unwrap();
        let entry = |leaf: MemberId| DeviceEntry {
            leaf,
            name: "device".to_owned(),
            added_at: 0,
        };
        own.devices = Some(SelfState {
            devices: vec![entry(id(1)), entry(id(2))],
            primary,
        });
        own.log = Some(LogRef {
            log: Fixed([3; 32]),
            read: Fixed([4; 32]),
            write: Fixed([5; 32]),
        });
        own.manage = Some(Fixed([6; 32]));
        state
    }

    fn tokens(state: &State) -> usize {
        let own = state.own.as_ref().unwrap();
        let is_tokens = |app: &&transfer::SelfApp| {
            matches!(app, transfer::SelfApp::Tokens { .. })
        };
        own.outbox.iter().filter(is_tokens).count()
    }

    #[test]
    fn the_primary_gives_the_tokens_once() {
        let mut state = two_devices();
        give_tokens(&mut state);
        assert_eq!(tokens(&state), 1);
        give_tokens(&mut state);
        assert_eq!(tokens(&state), 1);
    }

    #[test]
    fn the_primary_gives_no_tokens_while_a_commit_waits() {
        let mut state = two_devices();
        state.own.as_mut().unwrap().pending = Some(PendingCommit {
            commit: Blob::new(vec![1; 16]).unwrap(),
            seq: None,
            welcome: None,
            replies: Vec::new(),
            access: Vec::new(),
            close: Vec::new(),
            user: true,
            rotated: false,
            exclude: Vec::new(),
            leaving: None,
            device: None,
            rekey: None,
            returned: None,
            title: None,
        });
        give_tokens(&mut state);
        assert_eq!(tokens(&state), 0);
        state.own.as_mut().unwrap().pending = None;
        give_tokens(&mut state);
        assert_eq!(tokens(&state), 1);
    }
}
