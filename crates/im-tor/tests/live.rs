//! Live tests over the real Tor network, for a manual run before a
//! release: `cargo test -p im-tor --test live -- --ignored`.
//!
//! `TNOM_TEST_ONION` is `NAME.onion:PORT` of an HTTP onion service (the
//! default is the onion service of torproject.org). `TNOM_PT_DIR` is the
//! folder of `snowflake-client` for the Snowflake test.
use im_net::OnionDialer;
use im_tor::{tor_dirs, ArtiDialer, Bridges};
use std::{
    io::{Read, Write},
    path::PathBuf,
    time::{Duration, Instant},
};

const DEFAULT: &str =
    "2gzyxa5ihm7nsggfxnu52rck2vv4rvmdlkiu3zzui5du4xyclen53wid.onion:80";

fn reach(bridges: Bridges) {
    let target = std::env::var("TNOM_TEST_ONION")
        .unwrap_or_else(|_| DEFAULT.to_owned());
    let (host, port) = target.rsplit_once(':').unwrap();
    let programs = std::env::var("TNOM_PT_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    let dir = tempfile::tempdir().unwrap();
    let tor = ArtiDialer::new(
        tor_dirs(&dir.path().join("p")),
        bridges,
        programs,
    )
    .unwrap();
    let start = Instant::now();
    let deadline = start + Duration::from_secs(180);
    let mut stream =
        tor.dial(host, port.parse().unwrap(), deadline, &target).unwrap();
    eprintln!("connected in {:?}", start.elapsed());
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    write!(stream, "HEAD / HTTP/1.0\r\nHost: {host}\r\n\r\n").unwrap();
    let mut head = [0; 5];
    stream.read_exact(&mut head).unwrap();
    assert_eq!(&head, b"HTTP/");
    tor.stop();
}

#[test]
#[ignore]
fn reaches_an_onion_service() {
    reach(Bridges::Off);
}

#[test]
#[ignore]
fn reaches_it_by_snowflake() {
    reach(Bridges::Snowflake);
}
