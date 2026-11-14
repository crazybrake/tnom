//! Disposable peer for a real iOS onboarding and exact-byte exchange.
use super::*;
use im_core::server_code::ServerCode;

pub fn run(
    root: PathBuf,
    connection: ConnectionInfo,
    enrollment: Token,
) -> Result<()> {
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
    let mut peers = [peer, phone];
    spin(&mut peers, "peer open", |a| {
        a.iter().all(|s| matches!(s.state.phase, Phase::Open))
    })?;
    peers[0].perform(Action::Contact);
    spin(&mut peers, "contact code", |a| super::code(&a[0]).is_some())?;
    let invite = super::code(&peers[0]).unwrap();
    peers[0].perform(Action::ClosePanel);
    peers[1].perform(Action::Join(invite));
    spin(&mut peers, "paired phone", |a| {
        ready_direct(&a[0]) == 1 && ready_direct(&a[1]) == 1
    })?;
    let chat = peers[0].state.snapshot.chats[0].id.clone();
    send(&mut peers[0], &chat, "Hello from the disposable test peer");
    spin(&mut peers, "phone received", |a| {
        a[1].state.snapshot.chats[0]
            .messages
            .iter()
            .any(|m| m.text == "Hello from the disposable test peer")
    })?;
    peers[1].lock();
    spin(&mut peers, "phone vault closed", |a| !a[1].is_locking())?;
    println!("PHONE_PROFILE {}", root.join("phone").display());
    peers[0].perform(Action::Contact);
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
    let mut seen = std::collections::BTreeSet::new();
    loop {
        let peer = &mut peers[0];
        peer.tick();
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
