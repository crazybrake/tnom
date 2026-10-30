use std::{
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);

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

pub(crate) struct DeadlineSocket {
    socket: TcpStream,
    deadline: Instant,
}

impl DeadlineSocket {
    pub(crate) fn new(socket: TcpStream, deadline: Instant) -> Self {
        Self { socket, deadline }
    }

    pub(crate) fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = deadline;
    }

    pub(crate) fn check(&self) -> io::Result<()> {
        remaining(self.deadline).map(|_| ())
    }
}

impl Read for DeadlineSocket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(remaining(self.deadline)?))?;
        let count = self.socket.read(bytes)?;
        self.check()?;
        Ok(count)
    }
}

impl Write for DeadlineSocket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(remaining(self.deadline)?))?;
        let count = self.socket.write(bytes)?;
        self.check()?;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.set_write_timeout(Some(remaining(self.deadline)?))?;
        self.socket.flush()?;
        self.check()
    }
}
