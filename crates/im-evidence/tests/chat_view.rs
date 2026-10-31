use anyhow::Result;
use im_core::{
    client::{ChatId, Client, ConnectionInfo, JoinProblem},
    mailbox::Mailbox,
    vault::{random_bytes, record_get, record_put, Vault},
};
use im_server::QueueService;
use im_wire::{Fixed, Operation, Outcome, Reply, Request, Token};
use std::sync::{Arc, Mutex};
use tempfile::{tempdir, TempDir};

const PASSWORD: &[u8] = b"synthetic integration password";

struct Direct(Arc<Mutex<QueueService>>);

impl Mailbox for Direct {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let response = self.0.lock().unwrap().handle(Request {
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
            enrollment,
        })
    }

    fn mailbox(&self) -> Box<dyn Mailbox> {
        Box::new(Direct(self.service.clone()))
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

    fn pair(&self) -> Result<(Client, Client, ChatId, ChatId)> {
        let mut alice = self.client("a")?;
        let mut bob = self.client("b")?;
        let invitation = alice.create_invitation()?;
        let bob_chat = bob.import_invitation(&invitation)?;
        pump(&mut alice, &mut bob)?;
        let alice_chat = alice.snapshot()?.chats[0].id.clone();
        Ok((alice, bob, alice_chat, bob_chat))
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
fn snapshot_exposes_message_time() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, _) = fixture.pair()?;
    alice.send(chat, "hello")?;
    pump(&mut alice, &mut bob)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let snapshot = bob.snapshot()?;
    let message = &snapshot.chats[0].messages[0];
    assert!(message.timestamp > now - 300 && message.timestamp <= now + 5);
    Ok(())
}

#[test]
fn rename_changes_label_and_survives_reopen() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, bob, chat, _) = fixture.pair()?;
    alice.rename(chat, "Боб Иванов")?;
    assert_eq!(alice.snapshot()?.chats[0].label, "Боб Иванов");
    assert!(bob.snapshot()?.chats[0].label.starts_with("peer "));
    drop(alice);
    let alice = fixture.reopen("a")?;
    assert_eq!(alice.snapshot()?.chats[0].label, "Боб Иванов");
    Ok(())
}

#[test]
fn rename_refuses_empty_too_long_and_control_text() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    let before = alice.snapshot()?.chats[0].label.clone();
    let long = "x".repeat(65);
    let refused =
        ["", "   ", long.as_str(), "a\nb", "a\u{202e}b", "\u{1b}[31m"];
    for name in refused {
        assert!(alice.rename(chat.clone(), name).is_err(), "{name:?}");
        assert_eq!(alice.snapshot()?.chats[0].label, before);
    }
    alice.rename(chat, &"x".repeat(64))?;
    Ok(())
}

#[test]
fn incoming_messages_are_unread_until_marked() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, bob_chat) = fixture.pair()?;
    alice.send(chat.clone(), "one")?;
    alice.send(chat, "two")?;
    pump(&mut alice, &mut bob)?;
    let view = bob.snapshot()?.chats[0].clone();
    assert_eq!(view.unread, 2);
    assert_eq!(view.first_unread, Some(0));
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    assert_eq!(bob.snapshot()?.chats[0].unread, 2);
    bob.mark_read(bob_chat)?;
    let view = bob.snapshot()?.chats[0].clone();
    assert_eq!(view.unread, 0);
    assert_eq!(view.first_unread, None);
    drop(bob);
    let bob = fixture.reopen("b")?;
    assert_eq!(bob.snapshot()?.chats[0].unread, 0);
    Ok(())
}

#[test]
fn outgoing_messages_do_not_count_as_unread() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, _) = fixture.pair()?;
    alice.send(chat, "hello")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(alice.snapshot()?.chats[0].unread, 0);
    Ok(())
}

#[test]
fn old_profile_messages_count_as_read() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, _) = fixture.pair()?;
    alice.send(chat.clone(), "old")?;
    pump(&mut alice, &mut bob)?;
    drop(bob);
    let path = fixture.root.path().join("b");
    let mut vault = Vault::open(&path, PASSWORD)?;
    vault.transaction(|conn| {
        let mut state: serde_json::Value =
            record_get(conn, "client-state-v1")?.unwrap();
        for chat in state["chats"].as_array_mut().unwrap() {
            let fields = chat.as_object_mut().unwrap();
            fields.remove("read_count");
            fields.remove("label");
        }
        record_put(conn, "client-state-v1", &state)
    })?;
    drop(vault);
    let mut bob = fixture.reopen("b")?;
    let view = bob.snapshot()?.chats[0].clone();
    assert_eq!(view.unread, 0);
    assert!(view.label.starts_with("peer "));
    alice.send(chat, "new")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].unread, 1);
    Ok(())
}

fn join_problem(error: anyhow::Error) -> Option<JoinProblem> {
    error.downcast_ref::<JoinProblem>().copied()
}

#[test]
fn joining_your_own_invitation_names_the_reason() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let invitation = alice.create_invitation()?;
    let error = alice.import_invitation(&invitation).unwrap_err();
    assert_eq!(join_problem(error), Some(JoinProblem::OwnInvitation));
    Ok(())
}

#[test]
fn joining_a_damaged_invitation_names_the_reason() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let invitation = alice.create_invitation()?;
    for text in
        ["im1:abc", "not a code", &invitation[..invitation.len() / 2]]
    {
        let error = bob.import_invitation(text).unwrap_err();
        assert_eq!(join_problem(error), Some(JoinProblem::Invalid));
    }
    Ok(())
}

#[test]
fn joining_with_another_endpoint_names_the_reason() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let vault = Vault::create(&fixture.root.path().join("b"), PASSWORD)?;
    let mut bob = Client::initialize(
        vault,
        fixture.mailbox(),
        ConnectionInfo {
            endpoint: "localhost:1".into(),
            pin: Fixed([9; 32]),
        },
        fixture.enrollment.clone(),
    )?;
    let invitation = alice.create_invitation()?;
    let error = bob.import_invitation(&invitation).unwrap_err();
    assert_eq!(join_problem(error), Some(JoinProblem::OtherService));
    Ok(())
}
