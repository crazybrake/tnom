//! The move of the history of each chat to an own device (stage 3c).
mod common;
use anyhow::Result;
use common::Fixture;
use im_wire::{
    Blob, Operation, Outcome, Reply, Request, PROTOCOL_VERSION,
};

#[test]
fn a_transfer_log_is_made_on_a_server_with_the_feature() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, _, _) = fixture.pair()?;
    let log = alice.test_transfer_log()?.expect("a transfer log");
    let mut service = fixture.shared.service.lock().unwrap();
    let response = service.handle(Request {
        version: PROTOCOL_VERSION,
        request_id: 1,
        operation: Operation::Append {
            log: log.log,
            write: log.write,
            record: Blob::new(vec![1; 10])?,
            record_hash: None,
        },
    });
    assert!(matches!(
        response.outcome,
        Outcome::Ok(Reply::Appended { .. })
    ));
    Ok(())
}
