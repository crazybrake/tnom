use anyhow::Result;
use im_core::vault::Vault;
use im_server::QueueService;
use im_wire::{
    Blob, Code, Fixed, Operation, Outcome, QueueId, Reply, Request,
    Response, Token, MAX_ENVELOPE, MAX_FRAME,
};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const PASSWORD: &[u8] = b"queue test password";

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn service() -> (TempDir, QueueService) {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    let queue = QueueService::new(vault, Some(Fixed([1; 32]))).unwrap();
    (dir, queue)
}

fn call(service: &mut QueueService, operation: Operation) -> Response {
    let response = service.handle(Request {
        version: 1,
        request_id: u64::MAX,
        operation,
    });
    assert_eq!(response.version, 1);
    assert_eq!(response.request_id, u64::MAX);
    response
}

fn success(service: &mut QueueService, operation: Operation) -> Reply {
    match call(service, operation).outcome {
        Outcome::Ok(reply) => reply,
        Outcome::Error(code) => panic!("operation failed: {code:?}"),
    }
}

fn denied(service: &mut QueueService, operation: Operation, code: Code) {
    match call(service, operation).outcome {
        Outcome::Error(actual) => assert_eq!(actual, code),
        Outcome::Ok(_) => panic!("operation unexpectedly accepted"),
    }
}

fn queue(service: &mut QueueService) -> (QueueId, Token) {
    let op = Operation::CreateQueue { enrollment: Fixed([1; 32]) };
    match success(service, op) {
        Reply::Queue { queue, read } => (queue, read),
        _ => panic!("expected queue"),
    }
}

fn grant(
    service: &mut QueueService,
    queue: &QueueId,
    read: &Token,
) -> (QueueId, Token) {
    let op = Operation::CreateGrant {
        queue: queue.clone(),
        read: read.clone(),
        expires_at: now() + 3600,
    };
    match success(service, op) {
        Reply::Grant { grant_id, write, .. } => (grant_id, write),
        _ => panic!("expected grant"),
    }
}

fn put(
    queue: &QueueId,
    write: &Token,
    id: u8,
    bytes: Vec<u8>,
) -> Operation {
    Operation::Put {
        queue: queue.clone(),
        write: write.clone(),
        envelope_id: Fixed([id; 32]),
        payload: Blob::new(bytes).unwrap(),
    }
}

fn items(
    service: &mut QueueService,
    queue: &QueueId,
    read: &Token,
) -> Vec<im_wire::Entry> {
    match success(
        service,
        Operation::Fetch {
            queue: queue.clone(),
            read: read.clone(),
            limit: 32,
            after_position: 0,
        },
    ) {
        Reply::Items { entries } => entries,
        _ => panic!("expected entries"),
    }
}

#[test]
fn creates_distinct_queues_and_scoped_capabilities() {
    let (_dir, mut service) = service();
    let (first, read) = queue(&mut service);
    let (second, other_read) = queue(&mut service);
    assert_ne!(first, second);
    assert_ne!(read, other_read);
    denied(
        &mut service,
        Operation::Fetch {
            queue: second,
            read,
            limit: 1,
            after_position: 0,
        },
        Code::Unauthorized,
    );
}

#[test]
fn paged_fetch_can_pass_pending_entries_without_acknowledging_them() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    success(&mut service, put(&queue, &write, 21, vec![1]));
    success(&mut service, put(&queue, &write, 22, vec![2]));
    let entries = items(&mut service, &queue, &read);
    let Reply::Items { entries: page } = success(
        &mut service,
        Operation::Fetch {
            queue: queue.clone(),
            read: read.clone(),
            limit: 1,
            after_position: entries[0].position,
        },
    ) else {
        panic!("expected fetch page");
    };
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].envelope_id, Fixed([22; 32]));
    assert_eq!(items(&mut service, &queue, &read).len(), 2);
    denied(
        &mut service,
        Operation::Fetch {
            queue: queue.clone(),
            read: read.clone(),
            limit: 1,
            after_position: u64::MAX,
        },
        Code::Invalid,
    );
    assert_eq!(items(&mut service, &queue, &read).len(), 2);
}

#[test]
fn writer_and_enrollment_cannot_read_ack_or_manage() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (grant_id, write) = grant(&mut service, &queue, &read);
    success(&mut service, put(&queue, &write, 4, vec![8; 10]));
    for token in [write, Fixed([1; 32]), Fixed([9; 32])] {
        let operations = [
            Operation::Fetch {
                queue: queue.clone(),
                read: token.clone(),
                limit: 1,
                after_position: 0,
            },
            Operation::Ack {
                queue: queue.clone(),
                read: token.clone(),
                envelope_id: Fixed([4; 32]),
            },
            Operation::CreateGrant {
                queue: queue.clone(),
                read: token.clone(),
                expires_at: now() + 300,
            },
            Operation::RevokeGrant {
                queue: queue.clone(),
                read: token.clone(),
                grant_id: grant_id.clone(),
            },
        ];
        for operation in operations {
            denied(&mut service, operation, Code::Unauthorized);
        }
        if token != Fixed([1; 32]) {
            denied(
                &mut service,
                Operation::CreateQueue { enrollment: token },
                Code::Unauthorized,
            );
        }
    }
    let entries = items(&mut service, &queue, &read);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].payload.data(), &[8; 10]);
}

#[test]
fn put_retry_conflict_and_ack_tombstone_are_durable() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    let operation = put(&queue, &write, 5, vec![42; 20]);
    let first = success(&mut service, operation.clone());
    let second = success(&mut service, operation.clone());
    match (first, second) {
        (
            Reply::Accepted { position: a },
            Reply::Accepted { position: b },
        ) => assert_eq!(a, b),
        _ => panic!("expected accepted replies"),
    }
    denied(
        &mut service,
        put(&queue, &write, 5, vec![43; 20]),
        Code::Conflict,
    );
    assert_eq!(items(&mut service, &queue, &read).len(), 1);
    success(
        &mut service,
        Operation::Ack {
            queue: queue.clone(),
            read: read.clone(),
            envelope_id: Fixed([5; 32]),
        },
    );
    success(&mut service, operation);
    denied(
        &mut service,
        put(&queue, &write, 5, vec![43; 20]),
        Code::Conflict,
    );
    success(
        &mut service,
        Operation::Ack {
            queue: queue.clone(),
            read: read.clone(),
            envelope_id: Fixed([99; 32]),
        },
    );
    assert!(items(&mut service, &queue, &read).is_empty());
}

#[test]
fn revoked_grant_cannot_put_and_other_grants_keep_working() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (grant_id, write) = grant(&mut service, &queue, &read);
    let (_, other_write) = grant(&mut service, &queue, &read);
    success(
        &mut service,
        Operation::RevokeGrant {
            queue: queue.clone(),
            read: read.clone(),
            grant_id,
        },
    );
    denied(
        &mut service,
        put(&queue, &write, 6, vec![1]),
        Code::Unauthorized,
    );
    success(&mut service, put(&queue, &other_write, 7, vec![2]));
    assert_eq!(items(&mut service, &queue, &read).len(), 1);
}

#[test]
fn grant_expiry_is_checked_on_creation_and_put() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    for expires_at in [now(), now() + 604801, u64::MAX] {
        denied(
            &mut service,
            Operation::CreateGrant {
                queue: queue.clone(),
                read: read.clone(),
                expires_at,
            },
            Code::Invalid,
        );
    }
    let write = match success(
        &mut service,
        Operation::CreateGrant {
            queue: queue.clone(),
            read: read.clone(),
            expires_at: now() + 2,
        },
    ) {
        Reply::Grant { write, .. } => write,
        _ => panic!("expected grant"),
    };
    std::thread::sleep(std::time::Duration::from_secs(3));
    denied(
        &mut service,
        put(&queue, &write, 8, vec![1]),
        Code::Unauthorized,
    );
    assert!(items(&mut service, &queue, &read).is_empty());
}

#[test]
fn reopening_preserves_queue_grants_payload_and_ack_hash() -> Result<()> {
    let (dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    success(&mut service, put(&queue, &write, 9, vec![10; 12]));
    success(&mut service, put(&queue, &write, 10, vec![11; 12]));
    success(
        &mut service,
        Operation::Ack {
            queue: queue.clone(),
            read: read.clone(),
            envelope_id: Fixed([10; 32]),
        },
    );
    drop(service);
    let vault = Vault::open(&dir.path().join("profile"), PASSWORD)?;
    let mut service = QueueService::new(vault, None)?;
    success(&mut service, put(&queue, &write, 10, vec![11; 12]));
    let entries = items(&mut service, &queue, &read);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].payload.data(), &[10; 12]);
    Ok(())
}

#[test]
fn fetch_budget_allows_progress_for_large_envelopes() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    for id in 0..3 {
        success(
            &mut service,
            put(&queue, &write, id, vec![id; MAX_ENVELOPE]),
        );
    }
    for id in 0..3 {
        let response = call(
            &mut service,
            Operation::Fetch {
                queue: queue.clone(),
                read: read.clone(),
                limit: 32,
                after_position: 0,
            },
        );
        assert!(serde_json::to_vec(&response).unwrap().len() < MAX_FRAME);
        match response.outcome {
            Outcome::Ok(Reply::Items { entries }) => {
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].envelope_id, Fixed([id; 32]));
            }
            _ => panic!("expected bounded fetch"),
        }
        success(
            &mut service,
            Operation::Ack {
                queue: queue.clone(),
                read: read.clone(),
                envelope_id: Fixed([id; 32]),
            },
        );
    }
}

#[test]
fn pending_byte_quota_recovers_after_ack() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    for id in 0..128 {
        success(
            &mut service,
            put(&queue, &write, id, vec![id; MAX_ENVELOPE]),
        );
    }
    denied(
        &mut service,
        put(&queue, &write, 128, vec![0; MAX_ENVELOPE]),
        Code::Quota,
    );
    success(
        &mut service,
        Operation::Ack {
            queue: queue.clone(),
            read,
            envelope_id: Fixed([0; 32]),
        },
    );
    success(&mut service, put(&queue, &write, 128, vec![0; MAX_ENVELOPE]));
}

#[test]
fn enrollment_quota_and_rotation_are_persistent() -> Result<()> {
    let (dir, mut service) = service();
    for _ in 0..64 {
        queue(&mut service);
    }
    denied(
        &mut service,
        Operation::CreateQueue { enrollment: Fixed([1; 32]) },
        Code::Quota,
    );
    drop(service);
    let vault = Vault::open(&dir.path().join("profile"), PASSWORD)?;
    let mut service = QueueService::new(vault, Some(Fixed([2; 32])))?;
    denied(
        &mut service,
        Operation::CreateQueue { enrollment: Fixed([1; 32]) },
        Code::Unauthorized,
    );
    denied(
        &mut service,
        Operation::CreateQueue { enrollment: Fixed([2; 32]) },
        Code::Quota,
    );
    Ok(())
}

#[test]
fn invalid_version_and_limits_do_not_mutate_queue() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let operation = Operation::Fetch {
        queue: queue.clone(),
        read: read.clone(),
        limit: 1,
        after_position: 0,
    };
    let response =
        service.handle(Request { version: 2, request_id: 7, operation });
    assert_eq!(response.request_id, 7);
    assert!(matches!(response.outcome, Outcome::Error(Code::Invalid)));
    for limit in [0, 33, u32::MAX] {
        denied(
            &mut service,
            Operation::Fetch {
                queue: queue.clone(),
                read: read.clone(),
                limit,
                after_position: 0,
            },
            Code::Invalid,
        );
    }
    assert!(items(&mut service, &queue, &read).is_empty());
}

#[test]
fn no_enrollment_hash_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    assert!(QueueService::new(vault, None).is_err());
}

#[test]
fn pending_count_quota_bounds_small_envelopes() {
    let (_dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    for index in 0u64..=1000 {
        let mut id = [0; 32];
        id[..8].copy_from_slice(&index.to_be_bytes());
        let operation = Operation::Put {
            queue: queue.clone(),
            write: write.clone(),
            envelope_id: Fixed(id),
            payload: Blob::new(vec![]).unwrap(),
        };
        if index < 1000 {
            success(&mut service, operation);
        } else {
            denied(&mut service, operation, Code::Quota);
        }
    }
    assert_eq!(items(&mut service, &queue, &read).len(), 32);
}

#[test]
fn write_grants_cannot_cross_queue_scope() {
    let (_dir, mut service) = service();
    let (first, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &first, &read);
    let (second, other_read) = queue(&mut service);
    denied(
        &mut service,
        put(&second, &write, 1, vec![1]),
        Code::Unauthorized,
    );
    denied(
        &mut service,
        put(&Fixed([0; 16]), &write, 1, vec![1]),
        Code::Unauthorized,
    );
    assert!(items(&mut service, &second, &other_read).is_empty());
}

#[test]
fn encrypted_store_persists_only_hashes_of_capabilities() -> Result<()> {
    use sha2::{Digest, Sha256};
    let (dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    drop(service);
    let mut vault = Vault::open(&dir.path().join("profile"), PASSWORD)?;
    let stored: [u8; 32] = vault.get("server.enrollment.hash")?.unwrap();
    assert_eq!(stored.as_slice(), Sha256::digest([1; 32]).as_slice());
    vault.transaction(|conn| {
        let stored: Vec<u8> = conn.query_row(
            "SELECT read_hash FROM queue_queues WHERE id=?1",
            [queue.0.as_slice()],
            |row| row.get(0),
        )?;
        assert_eq!(stored, Sha256::digest(read.0).as_slice());
        let stored: Vec<u8> = conn.query_row(
            "SELECT write_hash FROM queue_grants WHERE queue_id=?1",
            [queue.0.as_slice()],
            |row| row.get(0),
        )?;
        assert_eq!(stored, Sha256::digest(write.0).as_slice());
        Ok(())
    })?;
    drop(vault);
    for entry in std::fs::read_dir(dir.path().join("profile"))? {
        let bytes = std::fs::read(entry?.path())?;
        for secret in [&read.0, &write.0, &[1; 32]] {
            assert!(!bytes.windows(32).any(|part| part == secret));
        }
    }
    Ok(())
}

#[test]
fn expiry_cleanup_is_bounded_and_auth_failure_does_no_cleanup(
) -> Result<()> {
    let (dir, mut service) = service();
    let (queue, read) = queue(&mut service);
    let (_, write) = grant(&mut service, &queue, &read);
    for id in 0..130 {
        success(&mut service, put(&queue, &write, id, vec![id]));
    }
    drop(service);
    let mut vault = Vault::open(&dir.path().join("profile"), PASSWORD)?;
    vault.transaction(|conn| {
        conn.execute("UPDATE queue_envelopes SET expires_at=1", [])?;
        Ok(())
    })?;
    let mut service = QueueService::new(vault, None)?;
    denied(
        &mut service,
        Operation::Fetch {
            queue: queue.clone(),
            read: Fixed([0; 32]),
            limit: 32,
            after_position: 0,
        },
        Code::Unauthorized,
    );
    drop(service);
    let mut vault = Vault::open(&dir.path().join("profile"), PASSWORD)?;
    vault.transaction(|conn| {
        let count: u32 = conn.query_row(
            "SELECT count(*) FROM queue_envelopes",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 130);
        Ok(())
    })?;
    let mut service = QueueService::new(vault, None)?;
    assert!(items(&mut service, &queue, &read).is_empty());
    drop(service);
    let mut vault = Vault::open(&dir.path().join("profile"), PASSWORD)?;
    vault.transaction(|conn| {
        let count: u32 = conn.query_row(
            "SELECT count(*) FROM queue_envelopes",
            [],
            |r| r.get(0),
        )?;
        assert!((1..130).contains(&count));
        Ok(())
    })?;
    let mut service = QueueService::new(vault, None)?;
    success(&mut service, put(&queue, &write, 129, vec![7]));
    let entries = items(&mut service, &queue, &read);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].payload.data(), &[7]);
    Ok(())
}

#[test]
fn enrollment_rotation_applies_to_already_open_service() -> Result<()> {
    let (dir, mut service) = service();
    let vault = Vault::open(&dir.path().join("profile"), PASSWORD)?;
    let _rotated = QueueService::new(vault, Some(Fixed([2; 32])))?;
    denied(
        &mut service,
        Operation::CreateQueue { enrollment: Fixed([1; 32]) },
        Code::Unauthorized,
    );
    success(
        &mut service,
        Operation::CreateQueue { enrollment: Fixed([2; 32]) },
    );
    Ok(())
}
