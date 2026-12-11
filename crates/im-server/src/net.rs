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
/// The pause after a failed accept.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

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

#[derive(Default)]
struct Inner {
    waiters: HashMap<LogId, Waiters>,
    /// One more at each write that wakes waiters.
    epoch: u64,
    /// The epoch of the last write to each log.
    last: HashMap<LogId, u64>,
    next: u64,
}

/// The waiting `watch` requests of each log, and the epoch of the last
/// write to each, so that a write between two watches of a connection
/// (also one that moves no `seq`: a join post, a deleted record) is news
/// for the next one.
#[derive(Default)]
struct Notices {
    inner: Mutex<Inner>,
}

/// A waiter in place, with the epoch at its start and the logs that had
/// a write since the previous watch of its connection.
struct Registered {
    id: u64,
    waiter: Arc<Waiter>,
    epoch: u64,
    missed: Vec<LogId>,
}

impl Notices {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    // A waiter for these logs. It is in place before the check of the
    // logs, so a write between the check and the wait wakes it. With no
    // `since` (the first watch of a connection) each log is missed.
    fn register(&self, logs: &[LogId], since: Option<u64>) -> Registered {
        let mut inner = self.lock();
        inner.next += 1;
        let id = inner.next;
        let epoch = inner.epoch;
        let missed = logs
            .iter()
            .filter(|log| {
                since.is_none_or(|since| {
                    inner.last.get(*log).is_some_and(|at| *at > since)
                })
            })
            .cloned()
            .collect();
        let waiter = Arc::new(Waiter::default());
        for log in logs {
            let list = inner.waiters.entry(log.clone()).or_default();
            list.push((id, waiter.clone()));
        }
        Registered { id, waiter, epoch, missed }
    }

    fn unregister(&self, id: u64, logs: &[LogId]) {
        let mut inner = self.lock();
        for log in logs {
            if let Some(list) = inner.waiters.get_mut(log) {
                list.retain(|(known, _)| *known != id);
                if list.is_empty() {
                    inner.waiters.remove(log);
                }
            }
        }
    }

    /// Notes the write of each log and wakes its waiters. A waiter that
    /// does not wait yet keeps the wake (a permit of `Notify`).
    fn fire(&self, logs: &[LogId]) {
        if logs.is_empty() {
            return;
        }
        let mut inner = self.lock();
        inner.epoch += 1;
        let epoch = inner.epoch;
        for log in logs {
            inner.last.insert(log.clone(), epoch);
            for (_, waiter) in inner.waiters.get(log).into_iter().flatten()
            {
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
                // out of file handles, for example: a pause, so that
                // the loop does not spin
                Err(error) => {
                    tracing::warn!(%error, "accept failed");
                    tokio::time::sleep(ACCEPT_PAUSE).await;
                    continue;
                }
            },
        };
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            shared.counters.rejected.fetch_add(1, Ordering::Relaxed);
            tracing::warn!("connection limit reached");
            continue;
        };
        // a number of this process names the connection in the log; the
        // address of the client is never logged
        let id =
            shared.counters.accepted.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::debug!("connection {id} opened");
        let shared = shared.clone();
        let acceptor = acceptor.clone();
        tokio::spawn(async move {
            shared.counters.active.fetch_add(1, Ordering::AcqRel);
            let end = connection(id, socket, acceptor, &shared).await;
            match end {
                Ok(reason) => {
                    tracing::debug!("connection {id} closed: {reason}");
                }
                Err(error) => tracing::debug!(
                    "connection {id} closed: {}",
                    format_args!("{error:#}")
                ),
            }
            shared.counters.active.fetch_sub(1, Ordering::AcqRel);
            drop(slot);
        });
    }
}

async fn connection(
    id: u64,
    socket: TcpStream,
    acceptor: TlsAcceptor,
    shared: &Shared,
) -> Result<&'static str> {
    socket.set_nodelay(true)?;
    let tls =
        match tokio::time::timeout(HANDSHAKE, acceptor.accept(socket))
            .await
        {
            Err(_) => return Ok("no TLS handshake in time"),
            Ok(Err(error)) => {
                return Err(anyhow!("TLS handshake failed: {error}"));
            }
            Ok(Ok(tls)) => tls,
        };
    tracing::debug!("connection {id}: TLS ready");
    let (mut reader, mut writer) = tokio::io::split(tls);
    // the epoch at the start of the last answered watch
    let mut since = None;
    loop {
        let idle = shared.settings.idle_timeout;
        let Ok(body) =
            tokio::time::timeout(idle, read_frame(&mut reader)).await
        else {
            return Ok("idle");
        };
        let body = match body {
            Ok(body) => body,
            Err(error) if is_closed(&error) => {
                return Ok("closed by the client")
            }
            Err(error) => return Err(error),
        };
        let (kind, response) = match parse(&body)? {
            Err(refused) => ("request of another version", refused),
            Ok(request) => {
                let kind = request.operation.kind();
                let response = match &request.operation {
                    Operation::Watch { .. } => {
                        watch(shared, request, &mut since, &mut reader)
                            .await?
                    }
                    _ => run(shared, request).await?,
                };
                (kind, response)
            }
        };
        match &response.outcome {
            Outcome::Ok(_) => {
                tracing::debug!("connection {id}: {kind} ok")
            }
            Outcome::Error(code) => {
                tracing::debug!("connection {id}: {kind} {code:?}");
            }
        }
        // a client that does not read its replies closes as an idle one
        let written = write_frame(&mut writer, &response);
        tokio::time::timeout(idle, written).await??;
    }
}

/// The client closed the connection between two frames.
fn is_closed(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|io| {
            matches!(
                io.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::BrokenPipe
            )
        })
    })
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
    // an operation that this server does not know gets `invalid`, and
    // the connection stays (docs/protocol.md)
    match serde_json::from_slice(body) {
        Ok(request) => Ok(Ok(request)),
        Err(_) => Ok(Err(refuse(im_wire::Code::Invalid))),
    }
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
    since: &mut Option<u64>,
    reader: &mut R,
) -> Result<Response> {
    let Operation::Watch { logs, wait } = &request.operation else {
        return run(shared, request).await;
    };
    let ids: Vec<LogId> =
        logs.iter().map(|entry| entry.log.clone()).collect();
    let wait = Duration::from_secs(u64::from((*wait).min(MAX_WATCH_WAIT)));
    let Registered { id, waiter, epoch, missed } =
        shared.notices.register(&ids, *since);
    // the check also checks each read token
    let mut first = run(shared, request.clone()).await;
    if let Ok(Response {
        outcome: Outcome::Ok(Reply::Changed { logs }),
        ..
    }) = &mut first
    {
        *since = Some(epoch);
        for log in missed {
            if !logs.contains(&log) {
                logs.push(log);
            }
        }
        if !logs.is_empty() {
            shared.notices.unregister(id, &ids);
            return first;
        }
    } else {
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
        let one = std::slice::from_ref(&log);
        let registered = notices.register(one, Some(0));
        assert!(registered.missed.is_empty());
        // the write comes before the wait starts
        notices.fire(one);
        let woke = tokio::time::timeout(
            Duration::from_millis(200),
            registered.waiter.notify.notified(),
        )
        .await;
        assert!(woke.is_ok());
        notices.unregister(registered.id, one);
        assert!(notices.lock().waiters.is_empty());
        // the next watch of the connection, from that epoch: no news;
        // from before the write: the write is news
        let later = notices.register(one, Some(registered.epoch + 1));
        assert!(later.missed.is_empty());
        let earlier = notices.register(one, Some(registered.epoch));
        assert_eq!(earlier.missed, vec![log]);
    }
}
