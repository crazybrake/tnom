//! Disposable peer for a real iOS onboarding and exact-byte exchange.
use super::*;
use im_core::server_code::ServerCode;
use std::io::BufRead;

// Numeric fixture input works with any Simulator keyboard language.
const PASSWORD: &str = "582946173029";

pub fn run(
    root: PathBuf,
    connection: ConnectionInfo,
    enrollment: Token,
    control: ServerControl,
) -> Result<()> {
    let linked_setup = SetupInput {
        connection: connection.clone(),
        enrollment: enrollment.clone(),
    };
    let code = ServerCode {
        connection: connection.clone(),
        enrollment: enrollment.clone(),
    }
    .encode();
    let mut peer = Session::new(root.join("peer"), false)?;
    peer.perform(Action::Unlock {
        password: PASSWORD.to_owned().into(),
        setup: Some(
            SetupInput {
                connection: connection.clone(),
                enrollment: enrollment.clone(),
            }
            .into(),
        ),
    });
    let mut phone = Session::new(root.join("phone"), false)?;
    phone.perform(Action::Unlock {
        password: PASSWORD.to_owned().into(),
        setup: Some(SetupInput { connection, enrollment }.into()),
    });
    let (extra, token, unavailable) = server(&root.join("unavailable"))?;
    let mut other = Session::new(root.join("other-peer"), false)?;
    other.perform(Action::Unlock {
        password: PASSWORD.to_owned().into(),
        setup: Some(
            SetupInput { connection: extra, enrollment: token }.into(),
        ),
    });
    let mut peers = vec![peer, phone, other];
    spin(&mut peers, "peer open", |a| {
        a.iter().all(|s| matches!(s.state.phase, Phase::Open))
    })?;
    peers[0].perform(Action::Contact(new_direct("Phone fixture")));
    spin(&mut peers, "contact code", |a| super::code(&a[0]).is_some())?;
    let invite = super::code(&peers[0]).unwrap();
    peers[0].perform(Action::ClosePanel);
    peers[1].perform(Action::Join(invite, None));
    spin(&mut peers, "paired phone", |a| {
        ready_direct(&a[0]) == 1 && ready_direct(&a[1]) == 1
    })?;
    let chat = peers[0].state.snapshot.chats[0].id.clone();
    peers[2].perform(Action::Contact(new_direct("Unavailable phone")));
    spin(&mut peers, "second contact", |a| super::code(&a[2]).is_some())?;
    let invite = super::code(&peers[2]).unwrap();
    peers[1]
        .perform(Action::Join(invite, Some("Unavailable fixture".into())));
    spin(&mut peers, "second server paired", |a| {
        ready_direct(&a[1]) == 2 && ready_direct(&a[2]) == 1
    })?;
    send(&mut peers[0], &chat, "Hello from the disposable test peer");
    spin(&mut peers, "phone received", |a| {
        a[1].state.snapshot.chats[0]
            .messages
            .iter()
            .any(|m| m.text == "Hello from the disposable test peer")
    })?;
    if std::env::args().nth(3).as_deref() == Some("group") {
        peers[1].perform(Action::CreateGroup("Name reset fixture".into()));
        spin(&mut peers, "group created", |a| {
            a[1].state.snapshot.chats.iter().any(|c| {
                c.kind == GroupKind::Group && c.setup == Setup::Ready
            })
        })?;
        let group = peers[1]
            .state
            .snapshot
            .chats
            .iter()
            .find(|c| c.kind == GroupKind::Group)
            .unwrap()
            .id
            .clone();
        peers[1].perform(Action::SelectChat(group.clone()));
        peers[1].perform(Action::SetName(Some("Fixture name".into())));
        spin(&mut peers, "own name set", |a| {
            a[1].state.snapshot.chats.iter().any(|c| {
                c.id == group
                    && c.own_name.as_deref() == Some("Fixture name")
            }) && !a[1].state.action_pending()
        })?;
        peers[1].perform(Action::Invite);
        spin(&mut peers, "group invite", |a| {
            super::code(&a[1]).is_some()
        })?;
        let invite = super::code(&peers[1]).unwrap();
        peers[1].perform(Action::ClosePanel);
        peers[0].perform(Action::Join(invite, None));
        spin(&mut peers, "group joined", |a| {
            a[0].state.snapshot.chats.iter().any(|c| {
                c.kind == GroupKind::Group && c.setup == Setup::Ready
            })
        })?;
        let mut linked = Session::new(root.join("linked"), false)?;
        linked.perform(Action::Unlock {
            password: PASSWORD.to_owned().into(),
            setup: Some(linked_setup.into()),
        });
        peers.push(linked);
        spin(&mut peers, "linked profile open", |a| {
            matches!(a[3].state.phase, Phase::Open)
        })?;
        peers[1].perform(Action::LinkPassword(PASSWORD.to_owned().into()));
        spin(&mut peers, "device code", |a| {
            a[1].state
                .snapshot
                .link
                .as_ref()
                .is_some_and(|link| link.code.is_some())
        })?;
        let code = peers[1]
            .state
            .snapshot
            .link
            .as_ref()
            .unwrap()
            .code
            .clone()
            .unwrap();
        peers[3].perform(Action::JoinDevice {
            code,
            name: "Linked fixture".into(),
        });
        spin(&mut peers, "device request", |a| {
            a[1].state
                .snapshot
                .link
                .as_ref()
                .is_some_and(|link| link.request.is_some())
        })?;
        peers[1].perform(Action::ConfirmLink(true));
        spin(&mut peers, "device confirmed", |a| {
            a[1].state.snapshot.devices.len() == 2
                && !a[1].state.action_pending()
        })?;
        peers[1].lock();
        peers[3].lock();
        spin(&mut peers, "own fixture vaults closed", |a| {
            !a[1].is_locking() && !a[3].is_locking()
        })?;
        // Finish fixture transfers explicitly, without UI polling timers.
        let open = |name| {
            im_core::client::Client::open(
                Vault::open(&root.join(name), PASSWORD.as_bytes())?,
                Box::new(|connection: &ConnectionInfo| {
                    Ok(Box::new(im_net::RemoteMailbox::connect(
                        &connection.endpoint,
                        connection.pin.clone(),
                    )?)
                        as Box<dyn im_core::mailbox::Mailbox>)
                }),
            )
        };
        let mut primary = open("phone")?;
        let mut linked = open("linked")?;
        primary.set_link_pause(Duration::ZERO);
        for _ in 0..12 {
            primary.sync()?;
            linked.sync()?;
            for peer in &mut peers {
                peer.tick();
            }
        }
        anyhow::ensure!(
            linked.snapshot()?.chats.iter().any(|c| {
                c.kind == GroupKind::Group
                    && c.setup == Setup::Ready
                    && c.own_name.as_deref() == Some("Fixture name")
            }),
            "linked fixture group did not arrive"
        );
        println!("ok: group reaches offline linked device");
    }
    unavailable.pause();
    peers[2].lock();
    peers[1].lock();
    spin(&mut peers, "phone vault closed", |a| !a[1].is_locking())?;
    println!("PHONE_PROFILE {}", root.join("phone").display());
    peers[0].perform(Action::Contact(new_direct("Next fixture")));
    spin(&mut peers, "new contact code", |a| {
        super::code(&a[0]).is_some()
    })?;
    // Only fresh, disposable stand credentials are printed here.
    println!("TEST_SERVER_CODE {}", code.as_str());
    println!(
        "TEST_CONTACT_CODE {}",
        super::code(&peers[0]).unwrap().as_str()
    );
    println!("SEND iOS probe: Привет שלום 👋");
    println!("SECOND_SERVER unavailable; primary reachable");
    let (signals, commands) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for command in std::io::stdin().lock().lines() {
            let Ok(command) = command else { break };
            if signals.send(command).is_err() {
                break;
            }
        }
    });
    let mut seen = std::collections::BTreeSet::new();
    let mut group_name = None;
    let mut legacy_peer_handoff = false;
    loop {
        let peer = &mut peers[0];
        peer.tick();
        let name = peer
            .state
            .snapshot
            .chats
            .iter()
            .find(|c| c.kind == GroupKind::Group)
            .and_then(|c| c.members.iter().find(|m| !m.own))
            .map(|m| m.own_name.clone());
        if name != group_name {
            println!("GROUP_PEER_NAME {name:?}");
            group_name = name;
        }
        for command in commands.try_iter() {
            if command == "settings-probe" {
                send(peer, &chat, "Settings incoming: Привет שלום 👋");
                println!("QUEUED settings incoming probe");
            } else if command == "pause" {
                control.pause();
                println!("PRIMARY paused");
            } else if command == "resume" {
                control.resume();
                println!("PRIMARY resumed");
            } else if command == "legacy-peer" {
                peer.lock();
                legacy_peer_handoff = true;
            }
        }
        if legacy_peer_handoff && !peer.is_locking() {
            println!(
                "LEGACY_PEER_PROFILE {}",
                root.join("peer").display()
            );
            legacy_peer_handoff = false;
        }
        let mut received = Vec::new();
        for chat in &peer.state.snapshot.chats {
            for message in &chat.messages {
                if !message.outgoing
                    && message.event.is_none()
                    && seen.insert(message.id.clone())
                {
                    received.push((chat.id.clone(), message.text.clone()));
                }
            }
        }
        for (chat, text) in received {
            if text == "iOS probe: Привет שלום 👋" {
                println!("PASS recipient exact bytes: {}", text.len());
            } else if text == "iOS recovery: Привет שלום 👋" {
                println!(
                    "PASS recovered recipient exact bytes: {}",
                    text.len()
                );
            } else {
                println!(
                    "received {} bytes (different fixture)",
                    text.len()
                );
            }
            peer.perform(Action::SelectChat(chat));
            peer.perform(Action::Send(format!("Echo: {text}").into()));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

pub fn verify(profile: PathBuf) -> Result<()> {
    let mut phone = Session::new(profile, false)?;
    phone.set_interface_active(false);
    phone.perform(Action::Unlock {
        password: PASSWORD.to_owned().into(),
        setup: None,
    });
    let mut sessions = [phone];
    spin(&mut sessions, "stored phone profile open", |a| {
        matches!(a[0].state.phase, Phase::Open)
    })?;
    let chats = &sessions[0].state.snapshot.chats;
    for (outgoing, expected) in [
        (true, "iOS probe: Привет שלום 👋"),
        (false, "Settings incoming: Привет שלום 👋"),
    ] {
        ensure_fixture(
            chats.iter().any(|chat| {
                chat.messages.iter().any(|message| {
                    message.outgoing == outgoing
                        && message.text.as_bytes() == expected.as_bytes()
                })
            }),
            if outgoing { "outgoing bytes" } else { "incoming bytes" },
        )?;
    }
    sessions[0].lock();
    spin(&mut sessions, "verified phone closed", |a| !a[0].is_locking())
}

fn ensure_fixture(valid: bool, what: &str) -> Result<()> {
    if !valid {
        bail!("fixture failed: {what}");
    }
    println!("PASS stored recipient {what}");
    Ok(())
}
