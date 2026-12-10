use crate::deadline::remaining;
use anyhow::{anyhow, ensure, Result};
use std::{
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        mpsc::{self, SyncSender},
        OnceLock,
    },
    thread,
    time::Instant,
};

struct Lookup {
    host: String,
    port: u16,
    deadline: Instant,
    answer: SyncSender<Option<Vec<SocketAddr>>>,
}

static RESOLVER: OnceLock<Option<SyncSender<Lookup>>> = OnceLock::new();

fn resolver() -> Result<&'static SyncSender<Lookup>> {
    RESOLVER
        .get_or_init(|| {
            let (send, jobs) = mpsc::sync_channel::<Lookup>(4);
            thread::Builder::new()
                .name("endpoint-resolver".into())
                .spawn(move || {
                    for job in jobs {
                        if remaining(job.deadline).is_err() {
                            let _ = job.answer.send(None);
                            continue;
                        }
                        let addresses = (job.host.as_str(), job.port)
                            .to_socket_addrs()
                            .ok()
                            .map(|items| items.collect());
                        let _ = job.answer.send(addresses);
                    }
                })
                .ok()
                .map(|_| send)
        })
        .as_ref()
        .ok_or_else(|| anyhow!("endpoint resolution failed"))
}

pub(crate) fn resolve(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<Vec<SocketAddr>> {
    remaining(deadline)?;
    if let Ok(address) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(address, port)]);
    }
    ensure!(!crate::is_onion(host), "an onion host goes only through Tor");
    #[cfg(test)]
    LOOKUPS.lock().unwrap().push(host.to_owned());
    let (answer, result) = mpsc::sync_channel(1);
    resolver()?
        .try_send(Lookup { host: host.to_owned(), port, deadline, answer })
        .map_err(|_| anyhow!("endpoint resolution unavailable"))?;
    let addresses = result
        .recv_timeout(remaining(deadline)?)
        .map_err(|_| anyhow!("endpoint resolution timed out"))?
        .ok_or_else(|| anyhow!("endpoint resolution failed"))?;
    remaining(deadline)?;
    Ok(addresses)
}

/// The hosts that went to the system resolver in this test process.
#[cfg(test)]
static LOOKUPS: std::sync::Mutex<Vec<String>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn lookups() -> Vec<String> {
    LOOKUPS.lock().unwrap().clone()
}
