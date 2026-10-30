use anyhow::{bail, Result};
use im_core::{
    client::{
        Client, ConnectionInfo, Delivery, Problem, Setup, Verification,
    },
    identity::load_identity,
    mailbox::Mailbox,
    mls::Provider,
    vault::{random_bytes, Vault},
};
use im_server::QueueService;
use im_wire::{Blob, Fixed, Operation, Outcome, Reply, Request, Token};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::{types::SignatureScheme, OpenMlsProvider};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::{tempdir, TempDir};

const PASSWORD: &[u8] = b"synthetic integration password";

struct Direct {
    service: Arc<Mutex<QueueService>>,
    puts: Arc<Mutex<Vec<Operation>>>,
}

impl Mailbox for Direct {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        if matches!(operation, Operation::Put { .. }) {
            self.puts.lock().unwrap().push(operation.clone());
        }
        let response = self.service.lock().unwrap().handle(Request {
            version: 1,
            request_id: 1,
            operation,
        });
        match response.outcome {
            Outcome::Ok(reply) => Ok(reply),
            Outcome::Error(code) => {
                Err(im_core::mailbox::ServiceError(code).into())
            }
        }
    }
}

struct Fixture {
    root: TempDir,
    service: Arc<Mutex<QueueService>>,
    puts: Arc<Mutex<Vec<Operation>>>,
    enrollment: Token,
}

impl Fixture {
    fn new() -> Result<Self> {
        let root = tempdir()?;
        let enrollment = Fixed(random_bytes()?);
        let vault = Vault::create(&root.path().join("s"), PASSWORD)?;
        let service = QueueService::new(vault, Some(enrollment.clone()))?;
        Ok(Self {
            root,
            service: Arc::new(Mutex::new(service)),
            puts: Arc::new(Mutex::new(Vec::new())),
            enrollment,
        })
    }

    fn mailbox(&self) -> Box<dyn Mailbox> {
        Box::new(Direct {
            service: self.service.clone(),
            puts: self.puts.clone(),
        })
    }

    fn client(&self, name: &str) -> Result<Client> {
        let vault = Vault::create(&self.root.path().join(name), PASSWORD)?;
        Client::initialize(
            vault,
            self.mailbox(),
            ConnectionInfo {
                endpoint: "127.0.0.1:1".into(),
                pin: Fixed([9; 32]),
            },
            self.enrollment.clone(),
        )
    }

    fn reopen(&self, name: &str) -> Result<Client> {
        Client::open(
            Vault::open(&self.root.path().join(name), PASSWORD)?,
            self.mailbox(),
        )
    }
}

fn pump(alice: &mut Client, bob: &mut Client) -> Result<()> {
    for _ in 0..6 {
        alice.sync()?;
        bob.sync()?;
    }
    Ok(())
}

#[test]
fn direct_chat_delivers_verifies_and_reopens_real_encrypted_profiles(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let invitation = alice.create_invitation()?;
    let chat = bob.import_invitation(&invitation)?;
    pump(&mut alice, &mut bob)?;
    let a = alice.snapshot()?.chats.remove(0);
    let b = bob.snapshot()?.chats.remove(0);
    assert_eq!(a.id, chat);
    assert_eq!(a.setup, Setup::Ready);
    assert_eq!(b.setup, Setup::Ready);
    assert_eq!(a.verification, Verification::Unverified);
    assert!(a.verification_code == b.verification_code);
    alice.send(chat.clone(), "synthetic message: Привет")?;
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::Queued,
    );
    pump(&mut alice, &mut bob)?;
    let b = bob.snapshot()?.chats.remove(0);
    assert!(b.messages[0].text == "synthetic message: Привет");
    bob.send(chat.clone(), "synthetic return message")?;
    pump(&mut alice, &mut bob)?;
    alice.verify(chat.clone(), &a.verification_code)?;
    bob.verify(chat.clone(), &a.verification_code)?;
    alice.set_draft(chat.clone(), "synthetic unsent draft")?;
    drop((alice, bob));
    let mut alice = fixture.reopen("a")?;
    let mut bob = fixture.reopen("b")?;
    let a = alice.snapshot()?.chats.remove(0);
    assert_eq!(a.verification, Verification::Verified);
    assert_eq!(a.messages.len(), 2);
    assert!(a.draft == "synthetic unsent draft");
    alice.send(chat, "synthetic message after restart")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 3);
    Ok(())
}

#[test]
fn server_acceptance_is_not_an_authenticated_peer_receipt() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let invitation = alice.create_invitation()?;
    let chat = bob.import_invitation(&invitation)?;
    pump(&mut alice, &mut bob)?;
    alice.send(chat, "synthetic receipt boundary")?;
    alice.sync()?;
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::ServerAccepted,
    );
    pump(&mut alice, &mut bob)?;
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::PeerReceived,
    );
    Ok(())
}

#[test]
fn replayed_setup_and_text_do_not_duplicate_state() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let invitation = alice.create_invitation()?;
    let chat = bob.import_invitation(&invitation)?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.import_invitation(&invitation)?, chat);
    alice.send(chat.clone(), "synthetic replay marker")?;
    pump(&mut alice, &mut bob)?;
    let puts = fixture.puts.lock().unwrap().clone();
    for operation in puts {
        let Operation::Put { queue, write, payload, .. } = operation
        else {
            continue;
        };
        let replay = Operation::Put {
            queue,
            write,
            envelope_id: Fixed(random_bytes()?),
            payload,
        };
        fixture.mailbox().request(replay)?;
    }
    pump(&mut alice, &mut bob)?;
    assert_eq!(alice.snapshot()?.chats.len(), 1);
    assert_eq!(bob.snapshot()?.chats.len(), 1);
    assert_eq!(alice.snapshot()?.chats[0].messages.len(), 1);
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 1);
    assert!(alice.verify(chat, "stale or unrelated comparison").is_err());
    assert_eq!(
        alice.snapshot()?.chats[0].verification,
        Verification::Unverified,
    );
    Ok(())
}

#[test]
fn a_consumed_invitation_cannot_add_a_second_identity() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let invitation = alice.create_invitation()?;
    bob.import_invitation(&invitation)?;
    pump(&mut alice, &mut bob)?;
    let original = alice.snapshot()?.chats[0].verification_code.clone();
    carol.import_invitation(&invitation)?;
    for _ in 0..3 {
        carol.sync()?;
        alice.sync()?;
    }
    assert_eq!(alice.snapshot()?.chats.len(), 1);
    assert!(alice.snapshot()?.chats[0].verification_code == original);
    assert_eq!(carol.snapshot()?.chats[0].setup, Setup::Pending);
    Ok(())
}

fn fault(fixture: &Fixture, client: &str, sql: &str) -> Result<()> {
    let mut vault =
        Vault::open(&fixture.root.path().join(client), PASSWORD)?;
    vault.transaction(|conn| {
        conn.execute_batch(sql)?;
        Ok(())
    })
}

#[test]
fn failed_send_discards_mutated_ratchet_and_preserves_draft() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    alice.set_draft(chat.clone(), "draft before failed send")?;
    fault(
        &fixture,
        "a",
        "CREATE TRIGGER fail_app BEFORE UPDATE
        ON im_records WHEN NEW.k='client-state-v1'
        BEGIN SELECT RAISE(ABORT,'injected'); END;",
    )?;
    assert!(alice.send(chat.clone(), "must roll back").is_err());
    assert!(alice.snapshot()?.chats[0].messages.is_empty());
    assert!(
        alice.snapshot()?.chats[0].draft == "draft before failed send"
    );
    fault(&fixture, "a", "DROP TRIGGER fail_app;")?;
    alice.send(chat, "ratchet recovers after failed send")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 1);
    assert!(
        bob.snapshot()?.chats[0].messages[0].text
            == "ratchet recovers after failed send"
    );
    Ok(())
}

#[test]
fn failed_receive_does_not_ack_or_emit_receipt() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    fixture.puts.lock().unwrap().clear();
    alice.send(chat, "retry incoming after rollback")?;
    alice.sync()?;
    let before = fixture.puts.lock().unwrap().len();
    fault(
        &fixture,
        "b",
        "CREATE TRIGGER fail_app BEFORE UPDATE
        ON im_records WHEN NEW.k='client-state-v1'
        AND length(NEW.v)>length(OLD.v)
        BEGIN SELECT RAISE(ABORT,'injected'); END;",
    )?;
    assert!(bob.sync().is_err());
    assert!(bob.snapshot()?.chats[0].messages.is_empty());
    assert_eq!(fixture.puts.lock().unwrap().len(), before);
    fault(&fixture, "b", "DROP TRIGGER fail_app;")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 1);
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::PeerReceived
    );
    Ok(())
}

fn rotation(fixture: &Fixture, chat: &str) -> Result<Vec<u8>> {
    let mut vault = Vault::open(&fixture.root.path().join("b"), PASSWORD)?;
    vault.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = load_identity(conn)?;
        let replacement = SignatureKeyPair::new(SignatureScheme::ED25519)?;
        let mut group = MlsGroup::load(
            provider.storage(),
            &GroupId::from_slice(&hex_id(chat)),
        )?
        .unwrap();
        let bundle = group.self_update_with_new_signer(
            &provider,
            &signer,
            NewSignerBundle {
                signer: &replacement,
                credential_with_key: CredentialWithKey {
                    credential: BasicCredential::new(
                        replacement.to_public_vec(),
                    )
                    .into(),
                    signature_key: replacement.to_public_vec().into(),
                },
            },
            LeafNodeParameters::default(),
        )?;
        Ok(bundle.commit().to_bytes()?)
    })
}

fn hex_id(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16)
                .unwrap()
        })
        .collect()
}

fn inject_mls(
    fixture: &Fixture,
    route: &Operation,
    packet: Vec<u8>,
) -> Result<()> {
    let Operation::Put { queue, write, .. } = route else {
        unreachable!()
    };
    let payload = Blob::new(serde_json::to_vec(&serde_json::json!({
        "kind": "mls", "body": Blob::new(packet)?,
    }))?)?;
    fixture.mailbox().request(Operation::Put {
        queue: queue.clone(),
        write: write.clone(),
        envelope_id: Fixed(random_bytes()?),
        payload,
    })?;
    Ok(())
}

#[test]
fn only_authenticated_rotation_blocks_and_block_survives_restart(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    let route = fixture.puts.lock().unwrap()[0].clone();
    let code = alice.snapshot()?.chats[0].verification_code.clone();
    alice.verify(chat.clone(), &code)?;
    let packet = rotation(&fixture, &chat)?;
    let mut forged = packet.clone();
    let last = forged.len() - 1;
    forged[last] ^= 1;
    inject_mls(&fixture, &route, forged)?;
    alice.sync()?;
    assert_eq!(
        alice.snapshot()?.chats[0].verification,
        Verification::Verified
    );
    inject_mls(&fixture, &route, packet)?;
    alice.sync()?;
    assert_eq!(
        alice.snapshot()?.chats[0].verification,
        Verification::KeyChanged
    );
    assert!(alice.send(chat.clone(), "blocked text").is_err());
    assert!(alice.verify(chat.clone(), &code).is_err());
    drop(alice);
    let mut alice = fixture.reopen("a")?;
    assert_eq!(
        alice.snapshot()?.chats[0].verification,
        Verification::KeyChanged
    );
    assert!(alice.snapshot()?.chats[0].verification_code == code);
    assert!(alice.send(chat, "still blocked after reopen").is_err());
    Ok(())
}

#[test]
fn invitation_grant_can_be_revoked_using_persisted_owner_data(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let invitation = alice.create_invitation()?;
    let vault = Vault::open(&fixture.root.path().join("a"), PASSWORD)?;
    let state: serde_json::Value = vault.get("client-state-v1")?.unwrap();
    let grant = &state["invitations"][0]["grant"];
    assert!(
        grant["grant_id"].is_string(),
        "the owner must retain its grant ID for revocation"
    );
    let grant_id = serde_json::from_value(grant["grant_id"].clone())?;
    fixture.mailbox().request(Operation::RevokeGrant {
        queue: serde_json::from_value(state["queue"].clone())?,
        read: serde_json::from_value(state["read"].clone())?,
        grant_id,
    })?;
    bob.import_invitation(&invitation)?;
    assert!(bob.sync().is_err());
    assert!(alice.snapshot()?.chats.is_empty());
    assert_eq!(bob.snapshot()?.chats[0].setup, Setup::Pending);
    Ok(())
}

struct LostReply {
    inner: Box<dyn Mailbox>,
    remaining: Arc<AtomicUsize>,
}

impl Mailbox for LostReply {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let put = matches!(operation, Operation::Put { .. });
        let reply = self.inner.request(operation)?;
        if put && self.remaining.load(Ordering::SeqCst) > 0 {
            self.remaining.fetch_sub(1, Ordering::SeqCst);
            bail!("synthetic lost response");
        }
        Ok(reply)
    }
}

#[test]
fn lost_put_response_retries_exact_durable_ciphertext() -> Result<()> {
    let fixture = Fixture::new()?;
    let remaining = Arc::new(AtomicUsize::new(0));
    let mut alice = Client::initialize(
        Vault::create(&fixture.root.path().join("a"), PASSWORD)?,
        Box::new(LostReply {
            inner: fixture.mailbox(),
            remaining: remaining.clone(),
        }),
        ConnectionInfo {
            endpoint: "127.0.0.1:1".into(),
            pin: Fixed([9; 32]),
        },
        fixture.enrollment.clone(),
    )?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    fixture.puts.lock().unwrap().clear();
    alice.send(chat, "durable immutable retry")?;
    remaining.store(2, Ordering::SeqCst);
    assert!(alice.sync().is_err());
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::Queued
    );
    drop(alice);
    let mut alice = Client::open(
        Vault::open(&fixture.root.path().join("a"), PASSWORD)?,
        Box::new(LostReply {
            inner: fixture.mailbox(),
            remaining: remaining.clone(),
        }),
    )?;
    assert!(alice.sync().is_err());
    bob.sync()?;
    alice.sync()?;
    let puts = fixture.puts.lock().unwrap();
    let Operation::Put { envelope_id: first_id, payload: first, .. } =
        &puts[0]
    else {
        unreachable!()
    };
    let repeated = puts
        .iter()
        .filter(|operation| {
            matches!(operation, Operation::Put { envelope_id, payload, .. }
            if envelope_id == first_id && payload.data() == first.data())
        })
        .count();
    assert_eq!(repeated, 2);
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::PeerReceived
    );
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 1);
    Ok(())
}

#[test]
fn duplicate_authenticated_message_resends_the_original_receipt(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    fixture.puts.lock().unwrap().clear();
    let message_id = bob.send(chat.clone(), "original duplicate text")?;
    pump(&mut alice, &mut bob)?;
    let route = fixture.puts.lock().unwrap()[0].clone();
    let receipt = fixture.puts.lock().unwrap()[1].clone();
    fixture.puts.lock().unwrap().clear();
    let mut vault = Vault::open(&fixture.root.path().join("b"), PASSWORD)?;
    let packet = vault.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = load_identity(conn)?;
        let mut group = MlsGroup::load(
            provider.storage(),
            &GroupId::from_slice(&hex_id(&chat)),
        )?
        .unwrap();
        let app = serde_json::to_vec(&serde_json::json!({
            "kind": "text", "version": 1,
            "message_id": Fixed::<32>(hex_id(&message_id).try_into()
                .unwrap()),
            "text": "original duplicate text", "timestamp": 1,
        }))?;
        Ok(group.create_message(&provider, &signer, &app)?.to_bytes()?)
    })?;
    inject_mls(&fixture, &route, packet)?;
    alice.sync()?;
    assert_eq!(alice.snapshot()?.chats[0].messages.len(), 1);
    let Operation::Put {
        envelope_id: receipt_id, payload: original, ..
    } = receipt
    else {
        unreachable!()
    };
    assert!(
        fixture.puts.lock().unwrap().iter().any(|operation| {
            matches!(operation, Operation::Put { envelope_id, payload, .. }
            if envelope_id == &receipt_id
                && payload.data() == original.data())
        }),
        "an authenticated duplicate must retry its durable receipt"
    );
    Ok(())
}

#[test]
fn pending_epoch_batch_does_not_hide_the_required_commit() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    let route = fixture.puts.lock().unwrap()[0].clone();
    let mut vault = Vault::open(&fixture.root.path().join("b"), PASSWORD)?;
    let (commit, packets) = vault.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = load_identity(conn)?;
        let mut group = MlsGroup::load(
            provider.storage(),
            &GroupId::from_slice(&hex_id(&chat)),
        )?
        .unwrap();
        let bundle = group.self_update(
            &provider,
            &signer,
            LeafNodeParameters::default(),
        )?;
        let commit = bundle.commit().to_bytes()?;
        group.merge_pending_commit(&provider)?;
        let mut packets = Vec::new();
        for _ in 0..32 {
            let app = serde_json::to_vec(&serde_json::json!({
                "kind": "text", "version": 1,
                "message_id": Fixed::<32>(random_bytes()?),
                "text": "bounded future-epoch text", "timestamp": 1,
            }))?;
            packets.push(
                group
                    .create_message(&provider, &signer, &app)?
                    .to_bytes()?,
            );
        }
        Ok((commit, packets))
    })?;
    for packet in packets {
        inject_mls(&fixture, &route, packet)?;
    }
    inject_mls(&fixture, &route, commit)?;
    for _ in 0..6 {
        alice.sync()?;
    }
    assert_eq!(
        alice.snapshot()?.chats[0].messages.len(),
        32,
        "a pending batch must not permanently hide a later commit"
    );
    Ok(())
}

struct HideAcceptance {
    inner: Box<dyn Mailbox>,
    held: Arc<Mutex<Option<Token>>>,
}

impl Mailbox for HideAcceptance {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let mut reply = self.inner.request(operation)?;
        if let Reply::Items { entries } = &mut reply {
            let held = self.held.lock().unwrap();
            entries
                .retain(|entry| held.as_ref() != Some(&entry.envelope_id));
        }
        Ok(reply)
    }
}

#[test]
fn text_before_acceptance_survives_pending_and_restart() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let held = Arc::new(Mutex::new(None));
    let mailbox = || {
        Box::new(HideAcceptance {
            inner: fixture.mailbox(),
            held: held.clone(),
        }) as Box<dyn Mailbox>
    };
    let mut bob = Client::initialize(
        Vault::create(&fixture.root.path().join("b"), PASSWORD)?,
        mailbox(),
        ConnectionInfo {
            endpoint: "127.0.0.1:1".into(),
            pin: Fixed([9; 32]),
        },
        fixture.enrollment.clone(),
    )?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    bob.sync()?;
    alice.sync()?;
    let Operation::Put { envelope_id, .. } =
        fixture.puts.lock().unwrap()[1].clone()
    else {
        unreachable!()
    };
    *held.lock().unwrap() = Some(envelope_id);
    alice.send(chat, "text may precede setup acceptance")?;
    alice.sync()?;
    bob.sync()?;
    assert_eq!(bob.snapshot()?.chats[0].setup, Setup::Pending);
    assert!(bob.snapshot()?.chats[0].messages.is_empty());
    let vault = Vault::open(&fixture.root.path().join("b"), PASSWORD)?;
    let state: serde_json::Value = vault.get("client-state-v1")?.unwrap();
    let Reply::Items { entries } =
        fixture.mailbox().request(Operation::Fetch {
            queue: serde_json::from_value(state["queue"].clone())?,
            read: serde_json::from_value(state["read"].clone())?,
            limit: 32,
            after_position: 0,
        })?
    else {
        unreachable!()
    };
    assert_eq!(
        entries.len(),
        2,
        "pending authenticated text must not be ACKed"
    );
    drop(bob);
    let mut bob = Client::open(vault, mailbox())?;
    *held.lock().unwrap() = None;
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 1);
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::PeerReceived
    );
    Ok(())
}

struct OfflinePuts {
    inner: Box<dyn Mailbox>,
    offline: Arc<AtomicBool>,
    attempts: Arc<AtomicUsize>,
}

impl Mailbox for OfflinePuts {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        if self.offline.load(Ordering::SeqCst)
            && matches!(operation, Operation::Put { .. })
        {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            bail!("synthetic transport failure");
        }
        self.inner.request(operation)
    }
}

#[test]
fn one_offline_turn_does_not_retry_every_queued_message() -> Result<()> {
    let fixture = Fixture::new()?;
    let offline = Arc::new(AtomicBool::new(false));
    let attempts = Arc::new(AtomicUsize::new(0));
    let mut alice = Client::initialize(
        Vault::create(&fixture.root.path().join("a"), PASSWORD)?,
        Box::new(OfflinePuts {
            inner: fixture.mailbox(),
            offline: offline.clone(),
            attempts: attempts.clone(),
        }),
        ConnectionInfo {
            endpoint: "127.0.0.1:1".into(),
            pin: Fixed([9; 32]),
        },
        fixture.enrollment.clone(),
    )?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    for _ in 0..20 {
        alice.send(chat.clone(), "bounded retry work")?;
    }
    offline.store(true, Ordering::SeqCst);
    assert!(alice.sync().is_err());
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        1,
        "a failing network must not consume the whole actor turn"
    );
    alice.set_draft(chat, "commands remain serviceable")?;
    assert!(
        alice.snapshot()?.chats[0].draft == "commands remain serviceable"
    );
    Ok(())
}

#[test]
fn expired_route_rejects_new_sends_and_preserves_draft() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    alice.set_draft(chat.clone(), "preserved expired-route draft")?;
    let mut vault = Vault::open(&fixture.root.path().join("a"), PASSWORD)?;
    vault.transaction(|conn| {
        let mut state: serde_json::Value =
            im_core::vault::record_get(conn, "client-state-v1")?.unwrap();
        state["chats"][0]["route"]["expires_at"] = 1.into();
        im_core::vault::record_put(conn, "client-state-v1", &state)
    })?;
    assert!(alice.send(chat, "cannot send after grant expiry").is_err());
    let view = alice.snapshot()?.chats.remove(0);
    assert_eq!(view.problem, Some(Problem::Expired));
    assert!(view.messages.is_empty());
    assert!(view.draft == "preserved expired-route draft");
    Ok(())
}

#[test]
fn revoked_route_is_visible_persistent_and_stops_new_sends() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let chat = bob.import_invitation(&alice.create_invitation()?)?;
    pump(&mut alice, &mut bob)?;
    let vault = Vault::open(&fixture.root.path().join("a"), PASSWORD)?;
    let state: serde_json::Value = vault.get("client-state-v1")?.unwrap();
    fixture.mailbox().request(Operation::RevokeGrant {
        queue: serde_json::from_value(state["queue"].clone())?,
        read: serde_json::from_value(state["read"].clone())?,
        grant_id: serde_json::from_value(
            state["invitations"][0]["grant"]["grant_id"].clone(),
        )?,
    })?;
    bob.send(chat.clone(), "first send discovers revoked permission")?;
    let error = bob.sync().unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Unauthorized));
    assert_eq!(
        bob.snapshot()?.chats[0].problem,
        Some(Problem::Unauthorized)
    );
    bob.set_draft(chat.clone(), "preserved rejected-route draft")?;
    assert!(bob.send(chat.clone(), "must not accept new send").is_err());
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    let view = bob.snapshot()?.chats.remove(0);
    assert_eq!(view.problem, Some(Problem::Unauthorized));
    assert!(view.draft == "preserved rejected-route draft");
    assert_eq!(view.messages.len(), 1);
    assert_eq!(view.messages[0].delivery, Delivery::Queued);
    assert!(bob.send(chat, "still rejected after reopen").is_err());
    Ok(())
}
