//! The async connection layer of tnomd: a task for each connection, the
//! TLS handshake, the frames, the wait of `watch`, the limit of
//! connections, and the idle timeout. A request runs in the blocking pool
//! under the lock of the service; no lock is held across an await.

use crate::QueueService;
use anyhow::{anyhow, ensure, Result};
use im_wire::{
    LogId, Operation, Outcome, Reply, Request, RequestHead, Response,
    MAX_FRAME, MAX_WATCH_WAIT, MIN_VERSION, PROTOCOL_VERSION,
};
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore};
use tokio_rustls::TlsAcceptor;
use zeroize::Zeroizing;

/// The time of a TLS handshake.
const HANDSHAKE: Duration = Duration::from_secs(10);

/// The limits of the connections.
#[derive(Clone, Debug)]
pub struct NetSettings {
    pub max_connections: usize,
    /// A connection with no frame for this time closes; a waiting
    /// `watch` is no idle time.
    pub idle_timeout: Duration,
}

impl Default for NetSettings {
    fn default() -> Self {
        Self {
            max_connections: 10_000,
            idle_timeout: Duration::from_secs(120),
        }
    }
}

/// Counters for the log (SIGUSR1) and the tests.
#[derive(Debug, Default)]
pub struct NetCounters {
    pub accepted: AtomicU64,
    pub rejected: AtomicU64,
    pub active: AtomicUsize,
    /// Requests that ran in the service.
    pub requests: AtomicU64,
}

/// A waiting `watch`: the logs that had news, and its wake.
#[derive(Default)]
struct Waiter {
    notify: Notify,
    hit: Mutex<Vec<LogId>>,
}

/// The waiters of one log, each with its ID.
type Waiters = Vec<(u64, Arc<Waiter>)>;

/// The waiting `watch` requests of each log.
#[derive(Default)]
struct Notices {
    waiters: Mutex<HashMap<LogId, Waiters>>,
    next: AtomicU64,
}

impl Notices {
    // A waiter for these logs. It is in place before the check of the
    // logs, so a write between the check and the wait wakes it.
    fn register(&self, logs: &[LogId]) -> (u64, Arc<Waiter>) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let waiter = Arc::new(Waiter::default());
        let mut map =
            self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        for log in logs {
            map.entry(log.clone()).or_default().push((id, waiter.clone()));
        }
        (id, waiter)
    }

    fn unregister(&self, id: u64, logs: &[LogId]) {
        let mut map =
            self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        for log in logs {
            if let Some(list) = map.get_mut(log) {
                list.retain(|(known, _)| *known != id);
                if list.is_empty() {
                    map.remove(log);
                }
            }
        }
    }

    /// Wakes each waiter of each log. A waiter that does not wait yet
    /// keeps the wake (a permit of `Notify`).
    fn fire(&self, logs: &[LogId]) {
        let map = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        for log in logs {
            for (_, waiter) in map.get(log).into_iter().flatten() {
                let mut hit =
                    waiter.hit.lock().unwrap_or_else(|e| e.into_inner());
                if !hit.contains(log) {
                    hit.push(log.clone());
                }
                waiter.notify.notify_one();
            }
        }
    }
}

struct Shared {
    service: Arc<Mutex<QueueService>>,
    notices: Notices,
    counters: Arc<NetCounters>,
    settings: NetSettings,
}

/// Serves connections until `stop` ends.
pub async fn serve(
    listener: TcpListener,
    config: Arc<rustls::ServerConfig>,
    service: Arc<Mutex<QueueService>>,
    settings: NetSettings,
    counters: Arc<NetCounters>,
    stop: impl Future<Output = ()>,
) -> Result<()> {
    let slots = Arc::new(Semaphore::new(settings.max_connections));
    let shared = Arc::new(Shared {
        service,
        notices: Notices::default(),
        counters,
        settings,
    });
    let acceptor = TlsAcceptor::from(config);
    tokio::pin!(stop);
    loop {
        let (socket, _) = tokio::select! {
            () = &mut stop => return Ok(()),
            accepted = listener.accept() => match accepted {
                Ok(pair) => pair,
                Err(_) => continue,
            },
        };
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            shared.counters.rejected.fetch_add(1, Ordering::Relaxed);
            tracing::warn!("connection limit reached");
            continue;
        };
        shared.counters.accepted.fetch_add(1, Ordering::Relaxed);
        let shared = shared.clone();
        let acceptor = acceptor.clone();
        tokio::spawn(async move {
            shared.counters.active.fetch_add(1, Ordering::AcqRel);
            let _ = connection(socket, acceptor, &shared).await;
            shared.counters.active.fetch_sub(1, Ordering::AcqRel);
            drop(slot);
        });
    }
}

async fn connection(
    socket: TcpStream,
    acceptor: TlsAcceptor,
    shared: &Shared,
) -> Result<()> {
    socket.set_nodelay(true)?;
    let tls =
        tokio::time::timeout(HANDSHAKE, acceptor.accept(socket)).await??;
    let (mut reader, mut writer) = tokio::io::split(tls);
    loop {
        let idle = shared.settings.idle_timeout;
        let Ok(body) =
            tokio::time::timeout(idle, read_frame(&mut reader)).await
        else {
            return Ok(());
        };
        let body = body?;
        let response = match parse(&body)? {
            Err(refused) => refused,
            Ok(request) => match &request.operation {
                Operation::Watch { .. } => {
                    watch(shared, request, &mut reader).await?
                }
                _ => run(shared, request).await?,
            },
        };
        write_frame(&mut writer, &response).await?;
    }
}

// The head first, so that a frame of another version gets its code.
fn parse(body: &[u8]) -> Result<Result<Request, Response>> {
    let head: RequestHead = serde_json::from_slice(body)
        .map_err(|_| anyhow!("invalid frame"))?;
    let refuse = |code| Response {
        version: PROTOCOL_VERSION,
        request_id: head.request_id,
        outcome: Outcome::Error(code),
    };
    if head.version < MIN_VERSION {
        return Ok(Err(refuse(im_wire::Code::Upgrade)));
    }
    if head.version > PROTOCOL_VERSION {
        return Ok(Err(refuse(im_wire::Code::Invalid)));
    }
    let request = serde_json::from_slice(body)
        .map_err(|_| anyhow!("invalid frame"))?;
    Ok(Ok(request))
}

// Runs one request in the blocking pool, then wakes the waiters of the
// logs that it wrote, out of the lock.
async fn run(shared: &Shared, request: Request) -> Result<Response> {
    let service = shared.service.clone();
    let (response, written) = tokio::task::spawn_blocking(move || {
        let mut service =
            service.lock().map_err(|_| anyhow!("service unavailable"))?;
        let response = service.handle(request);
        Ok::<_, anyhow::Error>((response, service.take_written()))
    })
    .await??;
    shared.counters.requests.fetch_add(1, Ordering::Relaxed);
    shared.notices.fire(&written);
    Ok(response)
}

// A `watch`: in place for the wakes first, then a check; with no news
// it waits for a wake, the end of its wait, or the close of the client.
async fn watch<R: AsyncRead + Unpin>(
    shared: &Shared,
    request: Request,
    reader: &mut R,
) -> Result<Response> {
    let Operation::Watch { logs, wait } = &request.operation else {
        return run(shared, request).await;
    };
    let ids: Vec<LogId> =
        logs.iter().map(|entry| entry.log.clone()).collect();
    let wait = Duration::from_secs(u64::from((*wait).min(MAX_WATCH_WAIT)));
    let (id, waiter) = shared.notices.register(&ids);
    let first = run(shared, request.clone()).await;
    let news = matches!(
        &first,
        Ok(Response { outcome: Outcome::Ok(Reply::Changed { logs }), .. })
            if !logs.is_empty()
    );
    let failed = !matches!(
        &first,
        Ok(Response { outcome: Outcome::Ok(Reply::Changed { .. }), .. })
    );
    if news || failed {
        shared.notices.unregister(id, &ids);
        return first;
    }
    // A client sends nothing while its watch waits: EOF or an error is
    // a close, and a byte is a breach of the protocol; both end it.
    let mut probe = [0u8; 1];
    let ended = tokio::select! {
        () = waiter.notify.notified() => None,
        () = tokio::time::sleep(wait) => None,
        read = reader.read(&mut probe) => Some(read),
    };
    shared.notices.unregister(id, &ids);
    match ended {
        Some(Ok(0) | Err(_)) => return Err(anyhow!("the client closed")),
        Some(Ok(_)) => return Err(anyhow!("data while a watch waits")),
        None => {}
    }
    let hit = waiter.hit.lock().map(|hit| hit.clone()).unwrap_or_default();
    let mut response = run(shared, request).await?;
    if let Outcome::Ok(Reply::Changed { logs }) = &mut response.outcome {
        for log in hit {
            if !logs.contains(&log) {
                logs.push(log);
            }
        }
    }
    Ok(response)
}

async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Zeroizing<Vec<u8>>> {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header).await?;
    let length = u32::from_be_bytes(header) as usize;
    ensure!((1..=MAX_FRAME).contains(&length), "invalid frame size");
    let mut body = Zeroizing::new(vec![0u8; length]);
    reader.read_exact(&mut body).await?;
    Ok(body)
}

async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    response: &Response,
) -> Result<()> {
    let bytes = Zeroizing::new(serde_json::to_vec(response)?);
    ensure!((1..=MAX_FRAME).contains(&bytes.len()), "frame too large");
    writer.write_all(&(bytes.len() as u32).to_be_bytes()).await?;
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::Fixed;

    #[tokio::test]
    async fn a_write_between_check_and_wait_wakes() {
        let notices = Notices::default();
        let log: LogId = Fixed([1; 32]);
        let (id, waiter) = notices.register(std::slice::from_ref(&log));
        // the write comes before the wait starts
        notices.fire(std::slice::from_ref(&log));
        let woke = tokio::time::timeout(
            Duration::from_millis(200),
            waiter.notify.notified(),
        )
        .await;
        assert!(woke.is_ok());
        notices.unregister(id, std::slice::from_ref(&log));
        assert!(notices.waiters.lock().unwrap().is_empty());
    }
}
