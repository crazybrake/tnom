//! A raw TCP relay. It copies bytes in both ways and never parses them,
//! so TLS passes through. A cut closes each live connection of this relay
//! and refuses new ones for a time. A run that needs to cut a group of
//! clients starts one relay for that group.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::watch;

/// The pause after a failed accept.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

struct Shared {
    /// Each cut raises this number; a pipe ends when it changes.
    cuts: watch::Sender<u64>,
    /// New connections are refused until this time.
    refuse_until: Mutex<Option<Instant>>,
}

pub struct Relay {
    addr: SocketAddr,
    shared: Arc<Shared>,
    runtime: Runtime,
}

impl Relay {
    /// Listens on `listen` and passes each connection to `to`.
    pub fn start(listen: SocketAddr, to: SocketAddr) -> Result<Relay> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let listener = std::net::TcpListener::bind(listen)
            .with_context(|| format!("relay cannot listen on {listen}"))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            cuts: watch::channel(0).0,
            refuse_until: Mutex::new(None),
        });
        let accept_shared = shared.clone();
        runtime.spawn(async move {
            let Ok(listener) = TcpListener::from_std(listener) else {
                return;
            };
            accept_loop(listener, to, accept_shared).await;
        });
        Ok(Relay { addr, shared, runtime })
    }

    /// The address that clients connect to.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Closes each live connection at once. New connections are closed
    /// at once too, until `for_` has passed; then the relay accepts
    /// again.
    pub fn cut_all(&self, for_: Duration) {
        *self.shared.refuse_until.lock().unwrap() =
            Some(Instant::now() + for_);
        self.shared.cuts.send_modify(|count| *count += 1);
    }

    /// Stops the relay and closes each connection.
    pub fn stop(self) {
        self.runtime.shutdown_background();
    }
}

async fn accept_loop(
    listener: TcpListener,
    to: SocketAddr,
    shared: Arc<Shared>,
) {
    loop {
        let Ok((client, _)) = listener.accept().await else {
            // for example EMFILE: a short pause, so the loop does not
            // spin while no descriptor is free
            tokio::time::sleep(ACCEPT_PAUSE).await;
            continue;
        };
        // subscribe before the check: a cut after the check then
        // closes this connection too
        let mut cuts = shared.cuts.subscribe();
        cuts.mark_unchanged();
        let refused = shared
            .refuse_until
            .lock()
            .unwrap()
            .is_some_and(|end| Instant::now() < end);
        if refused {
            drop(client);
            continue;
        }
        tokio::spawn(async move {
            let Ok(server) = TcpStream::connect(to).await else {
                return;
            };
            pipe(client, server, cuts).await;
        });
    }
}

async fn pipe(
    mut client: TcpStream,
    mut server: TcpStream,
    mut cuts: watch::Receiver<u64>,
) {
    let _ = client.set_nodelay(true);
    let _ = server.set_nodelay(true);
    tokio::select! {
        _ = tokio::io::copy_bidirectional(&mut client, &mut server) => {}
        _ = cuts.changed() => {}
    }
    // both streams drop here: a cut sends a close to each side
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream as StdStream;

    const LOCAL: &str = "127.0.0.1:0";

    fn echo_server() -> SocketAddr {
        let listener = std::net::TcpListener::bind(LOCAL).unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let mut buffer = [0u8; 1024];
                    while let Ok(count) = stream.read(&mut buffer) {
                        if count == 0
                            || stream.write_all(&buffer[..count]).is_err()
                        {
                            break;
                        }
                    }
                });
            }
        });
        addr
    }

    fn relay() -> Relay {
        Relay::start(LOCAL.parse().unwrap(), echo_server()).unwrap()
    }

    fn connect(addr: SocketAddr) -> StdStream {
        let stream = StdStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream
    }

    /// One echo round: true when the bytes came back.
    fn echoes(stream: &mut StdStream) -> bool {
        let mut answer = [0u8; 4];
        stream.write_all(b"ping").is_ok()
            && stream.read_exact(&mut answer).is_ok()
            && &answer == b"ping"
    }

    #[test]
    fn bytes_pass_both_ways() {
        let relay = relay();
        let mut stream = connect(relay.addr());
        assert!(echoes(&mut stream));
        assert!(echoes(&mut stream));
        relay.stop();
    }

    #[test]
    fn a_cut_closes_live_connections() {
        let relay = relay();
        let mut live = connect(relay.addr());
        assert!(echoes(&mut live));
        relay.cut_all(Duration::from_secs(2));
        let started = Instant::now();
        // the read ends with a close, not with the 5 s timeout
        let mut byte = [0u8; 1];
        assert!(matches!(live.read(&mut byte), Ok(0) | Err(_)));
        assert!(started.elapsed() < Duration::from_secs(4));
        // a new connection does not work during the cut
        let mut refused = connect(relay.addr());
        assert!(!echoes(&mut refused));
        // after the cut a new connection works; retry until the end
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let mut again = connect(relay.addr());
            if echoes(&mut again) {
                break;
            }
            assert!(Instant::now() < deadline, "no accept after the cut");
        }
        relay.stop();
    }
}
