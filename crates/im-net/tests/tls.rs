use anyhow::Result;
use im_core::mailbox::Mailbox;
use im_net::RemoteMailbox;
use im_wire::{Fixed, Operation, Outcome, Reply, Request, Response};
use rustls::pki_types::PrivatePkcs8KeyDer;
use sha2::{Digest, Sha256};
use std::{net::TcpListener, sync::Arc, thread};

fn serve(
    outcome: Outcome,
    version: u16,
    id_offset: u64,
    requests: usize,
) -> (String, im_wire::Token, thread::JoinHandle<()>) {
    serve_with(outcome, version, id_offset, requests, false)
}

/// With `read_all`, the server reads each request before it answers
/// the first one, as only a pipelined client can be served.
fn serve_with(
    outcome: Outcome,
    version: u16,
    id_offset: u64,
    requests: usize,
    read_all: bool,
) -> (String, im_wire::Token, thread::JoinHandle<()>) {
    let key =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])
            .unwrap();
    let cert = key.cert.der().clone();
    let pin = Fixed(Sha256::digest(cert.as_ref()).into());
    let provider = rustls::crypto::ring::default_provider();
    let config =
        rustls::ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert],
                PrivatePkcs8KeyDer::from(key.signing_key.serialize_der())
                    .into(),
            )
            .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap().to_string();
    let worker = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let timeout = Some(std::time::Duration::from_secs(3));
        socket.set_read_timeout(timeout).unwrap();
        socket.set_write_timeout(timeout).unwrap();
        let connection =
            rustls::ServerConnection::new(Arc::new(config)).unwrap();
        let mut stream = rustls::StreamOwned::new(connection, socket);
        if read_all {
            let mut ids = Vec::new();
            for _ in 0..requests {
                let Ok(request) =
                    im_wire::read_frame::<_, Request>(&mut stream)
                else {
                    return;
                };
                ids.push(request.request_id);
            }
            for id in ids {
                let response = Response {
                    version,
                    request_id: id + id_offset,
                    outcome: outcome.clone(),
                };
                im_wire::write_frame(&mut stream, &response).unwrap();
            }
            return;
        }
        for index in 0..requests {
            let request: Request = match im_wire::read_frame(&mut stream) {
                Ok(request) => request,
                Err(_) => return,
            };
            assert_eq!(request.version, im_wire::PROTOCOL_VERSION);
            assert_eq!(request.request_id, index as u64 + 1);
            let response = Response {
                version,
                request_id: request.request_id + id_offset,
                outcome: outcome.clone(),
            };
            im_wire::write_frame(&mut stream, &response).unwrap();
        }
    });
    (endpoint, pin, worker)
}

fn fetch() -> Operation {
    Operation::Fetch {
        log: Fixed([1; 32]),
        read: Fixed([2; 32]),
        after: 0,
        limit: 32,
    }
}

#[test]
fn pinned_tls_roundtrip_and_incremented_ids() -> Result<()> {
    let (endpoint, pin, worker) = serve(
        Outcome::Ok(Reply::Records { records: vec![], oldest: 1 }),
        im_wire::PROTOCOL_VERSION,
        0,
        2,
    );
    let result = RemoteMailbox::connect(&endpoint, pin);
    assert!(result.is_ok(), "valid pinned TLS must connect");
    let mut mailbox = result?;
    for _ in 0..2 {
        assert!(matches!(
            mailbox.request(fetch())?,
            Reply::Records { .. }
        ));
    }
    worker.join().unwrap();
    Ok(())
}

#[test]
fn a_batch_writes_each_request_before_it_reads_a_reply() -> Result<()> {
    let (endpoint, pin, worker) = serve_with(
        Outcome::Ok(Reply::Records { records: vec![], oldest: 1 }),
        im_wire::PROTOCOL_VERSION,
        0,
        3,
        true,
    );
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    let replies = mailbox.request_many(vec![fetch(), fetch(), fetch()]);
    assert_eq!(replies.len(), 3);
    for reply in replies {
        assert!(matches!(reply?, Reply::Records { .. }));
    }
    worker.join().unwrap();
    Ok(())
}

#[test]
fn a_reply_out_of_step_fails_the_rest_of_the_batch() -> Result<()> {
    let (endpoint, pin, worker) = serve_with(
        Outcome::Ok(Reply::Records { records: vec![], oldest: 1 }),
        im_wire::PROTOCOL_VERSION,
        1,
        2,
        true,
    );
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    let replies = mailbox.request_many(vec![fetch(), fetch()]);
    assert!(replies.iter().all(Result::is_err));
    // the connection went with the error
    assert!(mailbox.request(fetch()).is_err());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn hostname_endpoints_use_bounded_resolution_and_pinned_tls() -> Result<()>
{
    let (endpoint, pin, worker) = serve(
        Outcome::Ok(Reply::Records { records: vec![], oldest: 1 }),
        im_wire::PROTOCOL_VERSION,
        0,
        1,
    );
    let port = endpoint.rsplit_once(':').unwrap().1;
    let mut mailbox =
        RemoteMailbox::connect(&format!("localhost:{port}"), pin)?;
    assert!(matches!(mailbox.request(fetch())?, Reply::Records { .. }));
    worker.join().unwrap();
    Ok(())
}

#[test]
fn wrong_certificate_pin_rejects_handshake() {
    let (endpoint, _, worker) =
        serve(Outcome::Ok(Reply::Done), im_wire::PROTOCOL_VERSION, 0, 1);
    let result = RemoteMailbox::connect(&endpoint, Fixed([0; 32]));
    assert!(result.is_err());
    worker.join().unwrap();
}

#[test]
fn mismatched_response_id_is_rejected() -> Result<()> {
    let (endpoint, pin, worker) =
        serve(Outcome::Ok(Reply::Done), im_wire::PROTOCOL_VERSION, 1, 1);
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    assert!(mailbox.request(fetch()).is_err());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn unsupported_response_version_is_rejected() -> Result<()> {
    let (endpoint, pin, worker) = serve(Outcome::Ok(Reply::Done), 4, 0, 1);
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    assert!(mailbox.request(fetch()).is_err());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn oversized_fetch_batch_is_rejected() -> Result<()> {
    let entry = im_wire::Record {
        seq: 1,
        stored_at: 2,
        payload: Some(im_wire::Blob::new(vec![5])?),
        digest: im_wire::Fixed([0; 32]),
    };
    let (endpoint, pin, worker) = serve(
        Outcome::Ok(Reply::Records {
            records: vec![entry; 33],
            oldest: 1,
        }),
        1,
        0,
        1,
    );
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    assert!(mailbox.request(fetch()).is_err());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn wire_error_retains_typed_service_code() -> Result<()> {
    let (endpoint, pin, worker) = serve(
        Outcome::Error(im_wire::Code::Unauthorized),
        im_wire::PROTOCOL_VERSION,
        0,
        1,
    );
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    let error = mailbox.request(fetch()).unwrap_err();
    let rejected = error
        .downcast_ref::<im_core::mailbox::ServiceError>()
        .expect("service errors must retain their type");
    assert_eq!(rejected.0, im_wire::Code::Unauthorized);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn malformed_endpoints_are_rejected_without_connecting() {
    for endpoint in [
        "https://localhost:443",
        "localhost",
        "localhost:0",
        "localhost:65536",
        "localhost:443/private",
        "secret@localhost:443",
        "localhost: 443",
        "::1:443",
        "localhost:+443",
    ] {
        assert!(RemoteMailbox::connect(endpoint, Fixed([0; 32])).is_err());
    }
}

#[test]
fn server_adapter_performs_real_tls_exchange() -> Result<()> {
    let key =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])?;
    let cert = key.cert.der().to_vec();
    let pin = Fixed(Sha256::digest(&cert).into());
    let config =
        im_net::server_config(cert, key.signing_key.serialize_der())?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = listener.local_addr()?.to_string();
    let worker = thread::spawn(move || -> Result<()> {
        let (socket, _) = listener.accept()?;
        let mut stream = im_net::accept(socket, config)?;
        stream.begin_frame()?;
        let request: Request = im_wire::read_frame(&mut stream)?;
        assert!(matches!(
            request.operation,
            Operation::CheckEnrollment { .. }
        ));
        im_wire::write_frame(
            &mut stream,
            &Response {
                version: im_wire::PROTOCOL_VERSION,
                request_id: request.request_id,
                outcome: Outcome::Ok(Reply::Done),
            },
        )?;
        Ok(())
    });
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    assert!(matches!(
        mailbox.request(Operation::CheckEnrollment {
            enrollment: Fixed([3; 32]),
        })?,
        Reply::Done
    ));
    worker.join().unwrap()?;
    Ok(())
}

#[test]
fn tls_rejects_invalid_handshake_signature_with_correct_pin() -> Result<()>
{
    #[derive(Debug)]
    struct WrongSigner(Arc<rustls::sign::CertifiedKey>);

    impl rustls::server::ResolvesServerCert for WrongSigner {
        fn resolve(
            &self,
            _hello: rustls::server::ClientHello<'_>,
        ) -> Option<Arc<rustls::sign::CertifiedKey>> {
            Some(self.0.clone())
        }
    }

    let certified =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])?;
    let unrelated = rcgen::KeyPair::generate()?;
    let cert = certified.cert.der().clone();
    let pin = Fixed(Sha256::digest(cert.as_ref()).into());
    let private_key = PrivatePkcs8KeyDer::from(unrelated.serialize_der());
    let signer = rustls::crypto::ring::sign::any_supported_type(
        &private_key.into(),
    )?;
    let key = rustls::sign::CertifiedKey::new(vec![cert], signer);
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_cert_resolver(Arc::new(WrongSigner(Arc::new(key))));
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = listener.local_addr()?.to_string();
    let worker = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        assert!(im_net::accept(socket, Arc::new(config)).is_err());
    });
    assert!(RemoteMailbox::connect(&endpoint, pin).is_err());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn reply_kind_must_match_requested_operation() -> Result<()> {
    let (endpoint, pin, worker) =
        serve(Outcome::Ok(Reply::Done), im_wire::PROTOCOL_VERSION, 0, 1);
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    assert!(mailbox.request(fetch()).is_err());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn invite_state_roundtrips_over_pinned_tls() -> Result<()> {
    let expected = Reply::InviteState {
        invite: 3,
        next_at: 1_800_000_000,
        delayed: false,
    };
    let (endpoint, pin, worker) = serve(
        Outcome::Ok(expected.clone()),
        im_wire::PROTOCOL_VERSION,
        0,
        3,
    );
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    let operation = Operation::InviteState { secret: Fixed([5; 32]) };
    let first = mailbox.request(operation.clone());
    let batch = if first.is_ok() {
        mailbox.request_many(vec![operation.clone(), operation])
    } else {
        Vec::new()
    };
    drop(mailbox);
    worker.join().unwrap();
    let check = |reply| {
        assert!(matches!(
            reply,
            Reply::InviteState {
                invite: 3,
                next_at: 1_800_000_000,
                delayed: false
            }
        ));
    };
    check(first?);
    assert_eq!(batch.len(), 2);
    for result in batch {
        check(result?);
    }
    Ok(())
}

#[test]
fn invite_state_and_balance_replies_are_not_interchangeable() -> Result<()>
{
    let cases = [
        (
            Operation::InviteState { secret: Fixed([5; 32]) },
            Reply::Balance { invite: 3, next_at: 0 },
        ),
        (
            Operation::Balance { secret: Fixed([5; 32]) },
            Reply::InviteState { invite: 3, next_at: 0, delayed: true },
        ),
    ];
    for (operation, reply) in cases {
        let (endpoint, pin, worker) =
            serve(Outcome::Ok(reply), im_wire::PROTOCOL_VERSION, 0, 1);
        let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
        let error = mailbox.request(operation).unwrap_err();
        worker.join().unwrap();
        assert!(error.to_string().contains("response kind mismatch"));
    }
    Ok(())
}

#[test]
fn delete_record_takes_done() -> Result<()> {
    let (endpoint, pin, worker) =
        serve(Outcome::Ok(Reply::Done), im_wire::PROTOCOL_VERSION, 0, 1);
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    let reply = mailbox.request(Operation::DeleteRecord {
        log: im_wire::Fixed([1; 32]),
        seq: 3,
        token: im_wire::Fixed([2; 32]),
    })?;
    assert!(matches!(reply, Reply::Done));
    worker.join().unwrap();
    Ok(())
}

fn serve_raw(
    bytes: Vec<u8>,
) -> (String, im_wire::Token, thread::JoinHandle<()>) {
    let key =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])
            .unwrap();
    let cert = key.cert.der().to_vec();
    let pin = Fixed(Sha256::digest(&cert).into());
    let config =
        im_net::server_config(cert, key.signing_key.serialize_der())
            .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap().to_string();
    let worker = thread::spawn(move || {
        use std::io::Write;

        let (socket, _) = listener.accept().unwrap();
        let mut stream = im_net::accept(socket, config).unwrap();
        let _: Request = im_wire::read_frame(&mut stream).unwrap();
        stream.write_all(&bytes).unwrap();
        stream.flush().unwrap();
    });
    (endpoint, pin, worker)
}

#[test]
fn frame_length_is_rejected_before_waiting_for_body() -> Result<()> {
    let bytes = (im_wire::MAX_FRAME as u32 + 1).to_be_bytes().to_vec();
    let (endpoint, pin, worker) = serve_raw(bytes);
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    assert!(mailbox.request(fetch()).is_err());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn fetched_oversized_envelope_is_rejected() -> Result<()> {
    let payload = "A".repeat(174764);
    let body = format!(
        concat!(
            "{{\"version\":3,\"request_id\":1,\"outcome\":{{",
            "\"status\":\"ok\",\"value\":{{\"kind\":\"records\",",
            "\"records\":[{{\"seq\":1,\"stored_at\":2,",
            "\"payload\":\"{}\"}}],\"oldest\":1}}}}}}"
        ),
        payload
    );
    let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(body.as_bytes());
    let (endpoint, pin, worker) = serve_raw(bytes);
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    assert!(mailbox.request(fetch()).is_err());
    worker.join().unwrap();
    Ok(())
}

#[derive(Debug)]
struct AnyServer;

impl rustls::client::danger::ServerCertVerifier for AnyServer {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error>
    {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<
        rustls::client::danger::HandshakeSignatureValid,
        rustls::Error,
    > {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<
        rustls::client::danger::HandshakeSignatureValid,
        rustls::Error,
    > {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[test]
fn a_tls_1_2_client_is_refused() -> Result<()> {
    let key =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])?;
    let cert = key.cert.der().to_vec();
    let config =
        im_net::server_config(cert, key.signing_key.serialize_der())?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let worker = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        im_net::accept(socket, config).is_err()
    });
    let client = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS12])?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(AnyServer))
    .with_no_client_auth();
    let name = "localhost".try_into()?;
    let mut connection =
        rustls::ClientConnection::new(Arc::new(client), name)?;
    let mut socket = std::net::TcpStream::connect(address)?;
    let mut failed = false;
    while connection.is_handshaking() {
        if connection.complete_io(&mut socket).is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed);
    assert!(worker.join().unwrap());
    Ok(())
}

#[test]
fn a_tls_1_2_server_is_refused() -> Result<()> {
    let key =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])?;
    let cert = key.cert.der().clone();
    let pin = Fixed(Sha256::digest(cert.as_ref()).into());
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS12])?
    .with_no_client_auth()
    .with_single_cert(
        vec![cert],
        PrivatePkcs8KeyDer::from(key.signing_key.serialize_der()).into(),
    )?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = listener.local_addr()?.to_string();
    let worker = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        im_net::accept(socket, Arc::new(config)).is_err()
    });
    assert!(RemoteMailbox::connect(&endpoint, pin).is_err());
    assert!(worker.join().unwrap());
    Ok(())
}

/// A measurement, not a check: the time of one request on a real TLS
/// connection over loopback, with the server loop of `tnomd`
/// (`im_net::accept`, `begin_frame`, one frame in, one frame out).
/// `cargo test --release -p im-net --test tls -- --ignored --nocapture`
#[test]
#[ignore]
fn the_time_of_a_request_over_loopback() -> Result<()> {
    let key =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])?;
    let cert = key.cert.der().clone();
    let pin = Fixed(Sha256::digest(cert.as_ref()).into());
    let provider = rustls::crypto::ring::default_provider();
    let config =
        rustls::ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(
                vec![cert],
                PrivatePkcs8KeyDer::from(key.signing_key.serialize_der())
                    .into(),
            )?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = listener.local_addr()?.to_string();
    let config = Arc::new(config);
    let worker = thread::spawn(move || -> Result<()> {
        let (socket, _) = listener.accept()?;
        let mut channel = im_net::accept(socket, config)?;
        loop {
            channel.begin_frame()?;
            let Ok(request) =
                im_wire::read_frame::<_, Request>(&mut channel)
            else {
                return Ok(());
            };
            let response = Response {
                version: im_wire::PROTOCOL_VERSION,
                request_id: request.request_id,
                outcome: Outcome::Ok(Reply::Records {
                    records: vec![],
                    oldest: 1,
                }),
            };
            im_wire::write_frame(&mut channel, &response)?;
        }
    });
    let mut mailbox = RemoteMailbox::connect(&endpoint, pin)?;
    mailbox.request(fetch())?;
    let started = std::time::Instant::now();
    for _ in 0..20 {
        mailbox.request(fetch())?;
    }
    let each = started.elapsed().as_micros() / 20;
    eprintln!("a request over loopback: {each} us");
    drop(mailbox);
    let _ = worker.join();
    Ok(())
}
