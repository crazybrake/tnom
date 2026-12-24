use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);
const CANCEL_INTERVAL: Duration = Duration::from_millis(100);

/// A signal shared with the owner of a cancellable connection.
#[derive(Clone, Default)]
pub struct Cancellation {
    cancelled: Arc<AtomicBool>,
    parent: Option<Box<Cancellation>>,
}

impl Cancellation {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn reset(&self) {
        self.cancelled.store(false, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
            || self.parent.as_ref().is_some_and(|p| p.is_cancelled())
    }

    /// A child can stay cancelled after its owner resets the parent.
    pub fn child(&self) -> Self {
        Self { parent: Some(Box::new(self.clone())), ..Self::default() }
    }

    pub(crate) fn check(&self) -> io::Result<()> {
        if self.is_cancelled() {
            return Err(io::Error::other("network operation cancelled"));
        }
        Ok(())
    }

    pub(crate) fn wait_interval(
        &self,
        deadline: Instant,
    ) -> io::Result<Duration> {
        self.check()?;
        Ok(remaining(deadline)?.min(CANCEL_INTERVAL))
    }
}

pub(crate) fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                "network deadline exceeded",
            )
        })
}

pub(crate) fn operation_deadline(outer: Option<Instant>) -> Instant {
    let local = Instant::now() + TIMEOUT;
    outer.map_or(local, |outer| outer.min(local))
}

/// The deadline of one request: `TIMEOUT` at most, but a `watch` waits
/// by design and takes the deadline of its caller as it is.
pub fn request_deadline(
    operation: &im_wire::Operation,
    outer: Option<Instant>,
) -> Instant {
    match (operation, outer) {
        (im_wire::Operation::Watch { .. }, Some(outer)) => outer,
        _ => operation_deadline(outer),
    }
}

pub(crate) struct DeadlineSocket {
    socket: TcpStream,
    deadline: Instant,
    cancellation: Option<Cancellation>,
}

impl DeadlineSocket {
    pub(crate) fn new(socket: TcpStream, deadline: Instant) -> Self {
        Self { socket, deadline, cancellation: None }
    }

    pub(crate) fn set_cancellation(
        &mut self,
        cancellation: Option<Cancellation>,
    ) {
        self.cancellation = cancellation;
    }

    pub(crate) fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = deadline;
    }

    pub(crate) fn check(&self) -> io::Result<()> {
        if let Some(cancellation) = &self.cancellation {
            cancellation.check()?;
        }
        remaining(self.deadline).map(|_| ())
    }

    fn io<T>(
        &self,
        mut call: impl FnMut(&TcpStream, Duration) -> io::Result<T>,
    ) -> io::Result<T> {
        loop {
            let timeout = match &self.cancellation {
                Some(signal) => signal.wait_interval(self.deadline)?,
                None => remaining(self.deadline)?,
            };
            match call(&self.socket, timeout) {
                Err(error)
                    if self.cancellation.is_some()
                        && matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock
                                | io::ErrorKind::TimedOut
                        ) => {}
                result => {
                    let value = result?;
                    self.check()?;
                    return Ok(value);
                }
            }
        }
    }
}

impl Read for DeadlineSocket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.io(|mut socket, timeout| {
            socket.set_read_timeout(Some(timeout))?;
            socket.read(bytes)
        })
    }
}

impl Write for DeadlineSocket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.io(|mut socket, timeout| {
            socket.set_write_timeout(Some(timeout))?;
            socket.write(bytes)
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.io(|mut socket, timeout| {
            socket.set_write_timeout(Some(timeout))?;
            socket.flush()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_child_stays_cancelled_after_parent_resume() {
        let parent = Cancellation::default();
        let old = parent.child();
        parent.cancel();
        assert!(old.is_cancelled());
        old.cancel();
        parent.reset();
        assert!(old.is_cancelled());
        assert!(!parent.child().is_cancelled());
    }
}
