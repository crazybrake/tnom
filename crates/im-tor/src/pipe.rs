//! A Tor stream as a blocking TCP stream of the loopback interface.
use std::{io, net::TcpStream};
use tokio::io::{AsyncRead, AsyncWrite};

/// Give `stream` to the blocking side: a task copies the bytes both ways
/// between `stream` and one end of a loopback TCP pair; the caller gets
/// the other end. A stranger that connects to the short-lived listener
/// is dropped.
pub(crate) async fn pipe<S>(stream: S) -> io::Result<TcpStream>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let near = tokio::net::TcpStream::connect(address).await?;
    let own = near.local_addr()?;
    let mut far = loop {
        let (far, from) = listener.accept().await?;
        if from == own {
            break far;
        }
    };
    drop(listener);
    far.set_nodelay(true)?;
    near.set_nodelay(true)?;
    tokio::spawn(async move {
        let mut stream = stream;
        let _ = tokio::io::copy_bidirectional(&mut stream, &mut far).await;
    });
    let near = near.into_std()?;
    near.set_nonblocking(false)?;
    Ok(near)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn a_pipe_carries_bytes_both_ways() {
        let runtime = runtime();
        let (near, mut far) = tokio::io::duplex(1024);
        let mut socket = runtime.block_on(pipe(near)).unwrap();
        socket.write_all(b"hello").unwrap();
        let mut got = [0; 5];
        runtime.block_on(far.read_exact(&mut got)).unwrap();
        assert_eq!(&got, b"hello");
        runtime.block_on(far.write_all(b"world")).unwrap();
        socket.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"world");
    }

    #[test]
    fn a_pipe_closes_when_the_stream_closes() {
        let runtime = runtime();
        let (near, far) = tokio::io::duplex(1024);
        let mut socket = runtime.block_on(pipe(near)).unwrap();
        drop(far);
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut got = [0; 1];
        assert_eq!(socket.read(&mut got).unwrap(), 0);
    }
}
