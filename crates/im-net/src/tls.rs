use crate::{
    connector::endpoint_parts,
    deadline::{operation_deadline, remaining, DeadlineSocket, TIMEOUT},
    resolver::resolve,
    Cancellation, Channel,
};
use anyhow::{anyhow, ensure, Context, Result};
use im_wire::Token;
use rustls::{
    client::danger::{
        HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
    },
    crypto::{ring, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime},
    ClientConfig, ClientConnection, DigitallySignedStruct, ServerConfig,
    ServerConnection, SignatureScheme, StreamOwned,
};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug)]
struct PinnedCertificate {
    pin: Token,
}

impl ServerCertVerifier for PinnedCertificate {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let actual: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
        if actual != self.pin.0 {
            return Err(rustls::Error::General(
                "certificate pin mismatch".into(),
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            signature,
            &ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            signature,
            &ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub struct TlsChannel<C> {
    stream: StreamOwned<C, DeadlineSocket>,
    frame_budget: Duration,
}

pub type ServerChannel = TlsChannel<ServerConnection>;

impl<C> TlsChannel<C> {
    /// Start one request/response budget before each service frame.
    /// The same deadline covers response writes and flushes.
    pub fn begin_frame(&mut self) -> io::Result<()> {
        self.stream.sock.set_deadline(Instant::now() + self.frame_budget);
        self.stream.sock.check()
    }
}

impl<C> Read for TlsChannel<C>
where
    StreamOwned<C, DeadlineSocket>: Read,
{
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.stream.sock.check()?;
        let count = self.stream.read(bytes)?;
        self.stream.sock.check()?;
        Ok(count)
    }
}

impl<C> Write for TlsChannel<C>
where
    StreamOwned<C, DeadlineSocket>: Write,
{
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.sock.check()?;
        let count = self.stream.write(bytes)?;
        self.stream.sock.check()?;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.sock.check()?;
        self.stream.flush()?;
        self.stream.sock.check()
    }
}

impl Channel for TlsChannel<ClientConnection> {
    fn set_deadline(
        &mut self,
        deadline: Option<Instant>,
    ) -> io::Result<()> {
        // the caller gives the deadline of its request (TIMEOUT at most,
        // or the long one of a `watch`)
        let deadline =
            deadline.unwrap_or_else(|| operation_deadline(None));
        self.stream.sock.set_deadline(deadline);
        self.stream.sock.check()
    }
}

/// The TLS settings of a client: TLS 1.3 only, and the certificate of
/// the server must have the SHA-256 `pin`. A tool with its own I/O (for
/// example on tokio) uses the same settings as `connect`.
pub fn client_config(pin: Token) -> Result<ClientConfig> {
    Ok(ClientConfig::builder_with_provider(Arc::new(
        ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(PinnedCertificate { pin }))
    .with_no_client_auth())
}

pub(crate) fn connect(
    endpoint: &str,
    pin: Token,
) -> Result<Box<dyn Channel>> {
    connect_deadline(endpoint, pin, operation_deadline(None))
}

pub(crate) fn connect_deadline(
    endpoint: &str,
    pin: Token,
    deadline: Instant,
) -> Result<Box<dyn Channel>> {
    connect_cancellable(endpoint, pin, deadline, None)
}

pub(crate) fn connect_cancellable(
    endpoint: &str,
    pin: Token,
    deadline: Instant,
    cancellation: Option<Cancellation>,
) -> Result<Box<dyn Channel>> {
    remaining(deadline)?;
    let (host, port) = endpoint_parts(endpoint)?;
    let name = ServerName::try_from(host.to_owned())
        .map_err(|_| anyhow!("invalid endpoint"))?;
    let socket = match &cancellation {
        Some(signal) => dial_cancellable(host, port, deadline, signal)?,
        None => dial(host, port, deadline)?,
    };
    socket.set_nodelay(true)?;
    let connection =
        ClientConnection::new(Arc::new(client_config(pin)?), name)?;
    let mut stream = StreamOwned::new(
        connection,
        DeadlineSocket::new(socket, deadline),
    );
    stream.sock.set_cancellation(cancellation);
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .context("TLS handshake failed")?;
    }
    stream.sock.check()?;
    Ok(Box::new(TlsChannel { stream, frame_budget: TIMEOUT }))
}

fn dial(host: &str, port: u16, deadline: Instant) -> Result<TcpStream> {
    let mut last_error = None;
    for address in resolve(host, port, deadline)? {
        match TcpStream::connect_timeout(&address, remaining(deadline)?) {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error
        .map(anyhow::Error::from)
        .unwrap_or_else(|| anyhow!("no addresses"))
        .context("connection failed"))
}

// System DNS and TCP connect may block. This task owns no profile state
// and expires at the same deadline even if the caller stops waiting.
fn dial_cancellable(
    host: &str,
    port: u16,
    deadline: Instant,
    cancellation: &Cancellation,
) -> Result<TcpStream> {
    cancellation.check()?;
    let host = host.to_owned();
    let (send, receive) = mpsc::sync_channel(1);
    thread::Builder::new().name("endpoint-dial".into()).spawn(
        move || {
            let _ = send.send(dial(&host, port, deadline));
        },
    )?;
    loop {
        match receive.recv_timeout(cancellation.wait_interval(deadline)?) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(anyhow!("connection failed"));
            }
        }
    }
}

pub fn server_config(
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
) -> Result<Arc<ServerConfig>> {
    ensure!(!cert_der.is_empty(), "invalid TLS certificate");
    let key = PrivateKeyDer::try_from(key_der)
        .map_err(|_| anyhow!("invalid TLS private key"))?;
    let config = ServerConfig::builder_with_provider(Arc::new(
        ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(vec![CertificateDer::from(cert_der)], key)
    .map_err(|_| anyhow!("invalid TLS server configuration"))?;
    Ok(Arc::new(config))
}

/// Complete a bounded handshake and arm the first frame deadline.
/// Call begin_frame before each later request; omitting it fails closed.
pub fn accept(
    stream: TcpStream,
    config: Arc<ServerConfig>,
) -> Result<ServerChannel> {
    accept_for(stream, config, TIMEOUT)
}

fn accept_for(
    stream: TcpStream,
    config: Arc<ServerConfig>,
    budget: Duration,
) -> Result<ServerChannel> {
    stream.set_nodelay(true)?;
    let connection = ServerConnection::new(config)?;
    let mut stream = StreamOwned::new(
        connection,
        DeadlineSocket::new(stream, Instant::now() + budget),
    );
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|_| anyhow!("TLS handshake failed"))?;
    }
    stream.sock.check()?;
    let mut channel = TlsChannel { stream, frame_budget: budget };
    channel.begin_frame()?;
    Ok(channel)
}
#[cfg(test)]
mod tests {
    use super::*;
    use im_core::mailbox::Mailbox;
    use im_wire::{Fixed, Operation, Outcome, Reply, Request, Response};
    use std::{io::Write, net::TcpListener, thread, time::Instant};

    const BUDGET: Duration = Duration::from_millis(200);
    const LIMIT: Duration = Duration::from_millis(550);

    fn fixture() -> (TcpListener, Arc<ServerConfig>, Token) {
        let generated = rcgen::generate_simple_self_signed(vec![
            "localhost".to_owned(),
        ])
        .unwrap();
        let cert = generated.cert.der().to_vec();
        let pin = Fixed(Sha256::digest(&cert).into());
        let config =
            server_config(cert, generated.signing_key.serialize_der())
                .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        (listener, config, pin)
    }

    fn ack() -> Operation {
        Operation::CheckEnrollment { enrollment: Fixed([3; 32]) }
    }

    #[test]
    fn fragmented_handshake_cannot_renew_server_budget() {
        let (listener, config, _) = fixture();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let start = Instant::now();
            assert!(accept_for(socket, config, BUDGET).is_err());
            start.elapsed()
        });
        let mut socket = TcpStream::connect(address).unwrap();
        socket.set_nodelay(true).unwrap();
        socket.write_all(&[22, 3, 3, 0, 64]).unwrap();
        for _ in 0..25 {
            thread::sleep(Duration::from_millis(30));
            if socket.write_all(&[0]).is_err() {
                break;
            }
        }
        drop(socket);
        let elapsed = worker.join().unwrap();
        assert!(elapsed < LIMIT, "fragmented handshake exceeded budget");
    }

    #[test]
    fn cancellation_interrupts_a_request_waiting_for_a_reply() -> Result<()>
    {
        let (listener, config, pin) = fixture();
        let endpoint = listener.local_addr()?.to_string();
        let (received, waiting) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel::<()>(1);
        let peer = thread::spawn(move || -> Result<()> {
            let (socket, _) = listener.accept()?;
            let mut stream = accept(socket, config)?;
            let _: Request = im_wire::read_frame(&mut stream)?;
            received.send(())?;
            let _ = blocked.recv_timeout(Duration::from_secs(5));
            Ok(())
        });

        let cancellation = Cancellation::default();
        let signal = cancellation.clone();
        let (finished, result) = mpsc::sync_channel(1);
        let caller = thread::spawn(move || -> Result<()> {
            let mut mailbox = crate::RemoteMailbox::connect_cancellable(
                &endpoint,
                pin,
                Instant::now() + Duration::from_secs(8),
                signal,
            )?;
            finished.send(mailbox.request(ack()))?;
            Ok(())
        });

        waiting.recv_timeout(Duration::from_secs(3))?;
        cancellation.cancel();
        let outcome = result.recv_timeout(Duration::from_secs(2));
        let _ = release.send(());
        peer.join().unwrap()?;
        caller.join().unwrap()?;
        assert!(outcome?.is_err());
        Ok(())
    }

    #[test]
    fn fragmented_response_obeys_outer_request_deadline() -> Result<()> {
        let (listener, config, pin) = fixture();
        let address = listener.local_addr()?.to_string();
        let worker = thread::spawn(move || -> Result<()> {
            let (socket, _) = listener.accept()?;
            socket.set_nodelay(true)?;
            let mut stream = accept(socket, config)?;
            let request: Request = im_wire::read_frame(&mut stream)?;
            let response = Response {
                version: im_wire::PROTOCOL_VERSION,
                request_id: request.request_id,
                outcome: Outcome::Ok(Reply::Done),
            };
            let mut bytes = Vec::new();
            im_wire::write_frame(&mut bytes, &response)?;
            for chunk in bytes.chunks(3) {
                if stream.write_all(chunk).is_err()
                    || stream.flush().is_err()
                {
                    break;
                }
                thread::sleep(Duration::from_millis(30));
            }
            Ok(())
        });
        let mut mailbox = crate::RemoteMailbox::connect(&address, pin)?;
        mailbox.set_deadline(Some(Instant::now() + BUDGET));
        let start = Instant::now();
        let result = mailbox.request(ack());
        let elapsed = start.elapsed();
        worker.join().unwrap()?;
        assert!(result.is_err(), "slow response must time out");
        assert!(elapsed < LIMIT, "fragments renewed the request budget");
        Ok(())
    }

    #[test]
    fn fragmented_request_cannot_renew_server_frame_budget() -> Result<()>
    {
        let (listener, config, pin) = fixture();
        let address = listener.local_addr()?.to_string();
        let worker = thread::spawn(move || -> Result<(bool, Duration)> {
            let (socket, _) = listener.accept()?;
            let mut stream = accept_for(socket, config, BUDGET)?;
            let start = Instant::now();
            let result = im_wire::read_frame::<_, Request>(&mut stream);
            Ok((result.is_err(), start.elapsed()))
        });
        let mut stream = connect(&address, pin)?;
        let request = Request {
            version: im_wire::PROTOCOL_VERSION,
            request_id: 1,
            operation: ack(),
        };
        let mut bytes = Vec::new();
        im_wire::write_frame(&mut bytes, &request)?;
        for chunk in bytes.chunks(8) {
            if stream.write_all(chunk).is_err() || stream.flush().is_err()
            {
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        drop(stream);
        let (timed_out, elapsed) = worker.join().unwrap()?;
        assert!(timed_out, "fragmented frame must time out");
        assert!(elapsed < LIMIT, "fragments renewed the frame budget");
        Ok(())
    }

    #[test]
    fn fragmented_server_hello_cannot_renew_client_deadline() -> Result<()>
    {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?.to_string();
        let worker = thread::spawn(move || -> Result<()> {
            let (mut socket, _) = listener.accept()?;
            socket.set_nodelay(true)?;
            socket.write_all(&[22, 3, 3, 0, 64])?;
            for _ in 0..25 {
                thread::sleep(Duration::from_millis(30));
                if socket.write_all(&[0]).is_err() {
                    break;
                }
            }
            Ok(())
        });
        let start = Instant::now();
        let result = crate::RemoteMailbox::connect_with_deadline(
            &address,
            Fixed([0; 32]),
            Some(start + BUDGET),
        );
        let elapsed = start.elapsed();
        worker.join().unwrap()?;
        assert!(result.is_err());
        assert!(elapsed < LIMIT, "client handshake renewed its deadline");
        Ok(())
    }

    #[test]
    fn write_and_flush_obey_deadline_under_real_tcp_backpressure(
    ) -> Result<()> {
        let (listener, config, pin) = fixture();
        let address = listener.local_addr()?.to_string();
        let worker = thread::spawn(move || -> Result<()> {
            let (socket, _) = listener.accept()?;
            let _stream = accept(socket, config)?;
            thread::sleep(Duration::from_millis(800));
            Ok(())
        });
        let mut channel = connect(&address, pin)?;
        let payload = vec![0; 16 * 1024 * 1024];
        let start = Instant::now();
        channel.set_deadline(Some(start + BUDGET))?;
        let result =
            channel.write_all(&payload).and_then(|_| channel.flush());
        let elapsed = start.elapsed();
        drop(channel);
        worker.join().unwrap()?;
        assert!(result.is_err(), "backpressure must consume one budget");
        assert!(elapsed < LIMIT, "write or flush renewed its deadline");
        Ok(())
    }

    #[test]
    fn new_frames_reset_budget_without_capping_connection_lifetime(
    ) -> Result<()> {
        let (listener, config, pin) = fixture();
        let address = listener.local_addr()?.to_string();
        let worker = thread::spawn(move || -> Result<()> {
            let (socket, _) = listener.accept()?;
            let mut stream = accept_for(socket, config, BUDGET)?;
            for index in 0..3 {
                stream.begin_frame()?;
                let start = Instant::now();
                let request =
                    im_wire::read_frame::<_, Request>(&mut stream);
                eprintln!(
                    "server frame {index} read_ms={} ok={}",
                    start.elapsed().as_millis(),
                    request.is_ok()
                );
                let request = request?;
                im_wire::write_frame(
                    &mut stream,
                    &Response {
                        version: im_wire::PROTOCOL_VERSION,
                        request_id: request.request_id,
                        outcome: Outcome::Ok(Reply::Done),
                    },
                )?;
                eprintln!(
                    "server frame {index} total_ms={}",
                    start.elapsed().as_millis()
                );
            }
            Ok(())
        });
        let mut mailbox = crate::RemoteMailbox::connect(&address, pin)?;
        let start = Instant::now();
        for index in 0..3 {
            let request_start = Instant::now();
            let reply = mailbox.request(ack());
            eprintln!(
                "client frame {index} roundtrip_ms={} ok={}",
                request_start.elapsed().as_millis(),
                reply.is_ok()
            );
            assert!(matches!(reply?, Reply::Done));
            thread::sleep(Duration::from_millis(120));
        }
        assert!(start.elapsed() > BUDGET);
        worker.join().unwrap()?;
        Ok(())
    }
}
