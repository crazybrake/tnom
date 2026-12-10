use anyhow::Result;
use im_core::vault::Vault;
use im_server::QueueService;
use im_wire::{
    Blob, Code, Fixed, Hash, LogId, Operation, Outcome, Record, Reply,
    Request, Response, Token, MAX_JOIN_REQUEST, PROTOCOL_VERSION,
};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use tempfile::TempDir;

const PASSWORD: &[u8] = b"log test password";
const ENROLLMENT: Token = Fixed([1; 32]);
const DAY: u64 = 24 * 60 * 60;

// Each test runs in its own thread, so each test has its own clock.
thread_local! {
    static CLOCK: Cell<u64> = const { Cell::new(1_800_000_000) };
}

fn clock() -> u64 {
    CLOCK.with(Cell::get)
}

fn service() -> (TempDir, QueueService) {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    let mut service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    service.set_clock(clock);
    (dir, service)
}

fn call(service: &mut QueueService, operation: Operation) -> Response {
    let response = service.handle(Request {
        version: PROTOCOL_VERSION,
        request_id: 9,
        operation,
    });
    assert_eq!(response.request_id, 9);
    response
}

fn ok(service: &mut QueueService, operation: Operation) -> Reply {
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

fn hash(token: &Token) -> Hash {
    Fixed(Sha256::digest(token.0).into())
}

struct Log {
    id: LogId,
    read: Token,
    write: Token,
    manage: Token,
}

fn log(service: &mut QueueService) -> Log {
    let read = Fixed([2; 32]);
    let write = Fixed([3; 32]);
    let manage = Fixed([4; 32]);
    let reply = ok(
        service,
        Operation::CreateLog {
            enrollment: Some(ENROLLMENT),
            token: None,
            read_hash: hash(&read),
            write_hash: hash(&write),
            manage_hash: hash(&manage),
            kind: None,
        },
    );
    let Reply::Log { log } = reply else { panic!("expected a log") };
    Log { id: log, read, write, manage }
}

fn append(
    service: &mut QueueService,
    log: &Log,
    bytes: Vec<u8>,
) -> Response {
    call(
        service,
        Operation::Append {
            log: log.id.clone(),
            write: log.write.clone(),
            record: Blob::new(bytes).unwrap(),
            record_hash: None,
        },
    )
}

fn fetch(
    service: &mut QueueService,
    log: &Log,
    after: u64,
    limit: u32,
) -> (Vec<Record>, u64) {
    let reply = ok(
        service,
        Operation::Fetch {
            log: log.id.clone(),
            read: log.read.clone(),
            after,
            limit,
        },
    );
    let Reply::Records { records, oldest } = reply else {
        panic!("expected records")
    };
    (records, oldest)
}

fn seq(response: Response) -> u64 {
    match response.outcome {
        Outcome::Ok(Reply::Appended { seq }) => seq,
        other => panic!("expected an append: {other:?}"),
    }
}

#[test]
fn create_log_needs_enrollment() {
    let (_dir, mut service) = service();
    denied(
        &mut service,
        Operation::CreateLog {
            enrollment: Some(Fixed([9; 32])),
            token: None,
            read_hash: Fixed([0; 32]),
            write_hash: Fixed([0; 32]),
            manage_hash: Fixed([0; 32]),
            kind: None,
        },
        Code::Unauthorized,
    );
    let check = Operation::CheckEnrollment { enrollment: ENROLLMENT };
    assert!(matches!(ok(&mut service, check), Reply::Done));
    let wrong = Operation::CheckEnrollment { enrollment: Fixed([9; 32]) };
    denied(&mut service, wrong, Code::Unauthorized);
}

#[test]
fn append_and_fetch_keep_order_and_numbers() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    for (index, byte) in [7u8, 8, 9].into_iter().enumerate() {
        let number = seq(append(&mut service, &log, vec![byte]));
        assert_eq!(number, index as u64 + 1);
    }
    let (records, oldest) = fetch(&mut service, &log, 0, 32);
    let bytes: Vec<u8> = records
        .iter()
        .map(|r| r.payload.as_ref().unwrap().data()[0])
        .collect();
    assert_eq!(bytes, [7, 8, 9]);
    assert_eq!(oldest, 1);
    let (records, _) = fetch(&mut service, &log, 1, 1);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].seq, 2);
}

#[test]
fn wrong_tokens_are_unauthorized() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let wrong = Fixed([9; 32]);
    let bad_write = Log { write: wrong.clone(), ..log };
    let response = append(&mut service, &bad_write, vec![1]);
    assert!(matches!(
        response.outcome,
        Outcome::Error(Code::Unauthorized)
    ));
    denied(
        &mut service,
        Operation::Fetch {
            log: bad_write.id.clone(),
            read: wrong.clone(),
            after: 0,
            limit: 1,
        },
        Code::Unauthorized,
    );
    denied(
        &mut service,
        Operation::CreateJoinBox {
            enrollment: Some(ENROLLMENT),
            token: None,
            log: bad_write.id.clone(),
            manage: wrong,
        },
        Code::Unauthorized,
    );
}

#[test]
fn two_commits_for_one_epoch_are_both_stored() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    assert_eq!(seq(append(&mut service, &log, vec![1])), 1);
    assert_eq!(seq(append(&mut service, &log, vec![2])), 2);
}

#[test]
fn rotate_tokens_replaces_all_three_hashes() {
    let (_dir, mut service) = service();
    let old = log(&mut service);
    let fresh = Log {
        id: old.id.clone(),
        read: Fixed([12; 32]),
        write: Fixed([13; 32]),
        manage: Fixed([14; 32]),
    };
    ok(
        &mut service,
        Operation::RotateTokens {
            log: old.id.clone(),
            manage: old.manage.clone(),
            read_hash: hash(&fresh.read),
            write_hash: hash(&fresh.write),
            manage_hash: hash(&fresh.manage),
        },
    );
    let refused = append(&mut service, &old, vec![1]);
    assert!(matches!(refused.outcome, Outcome::Error(Code::Unauthorized)));
    assert_eq!(seq(append(&mut service, &fresh, vec![1])), 1);
    fetch(&mut service, &fresh, 0, 1);
    denied(
        &mut service,
        Operation::RotateTokens {
            log: old.id.clone(),
            manage: old.manage.clone(),
            read_hash: hash(&old.read),
            write_hash: hash(&old.write),
            manage_hash: hash(&old.manage),
        },
        Code::Unauthorized,
    );
}

#[test]
fn rotate_tokens_needs_the_manage_token() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    denied(
        &mut service,
        Operation::RotateTokens {
            log: log.id.clone(),
            manage: log.write.clone(),
            read_hash: hash(&log.read),
            write_hash: hash(&log.write),
            manage_hash: hash(&log.manage),
        },
        Code::Unauthorized,
    );
}

#[test]
fn append_rate_is_limited_for_each_log() {
    let (_dir, mut service) = service();
    let first = log(&mut service);
    let second = log(&mut service);
    for _ in 0..300 {
        seq(append(&mut service, &first, vec![1]));
    }
    let limited = append(&mut service, &first, vec![1]);
    assert!(matches!(limited.outcome, Outcome::Error(Code::Quota)));
    seq(append(&mut service, &second, vec![1]));
    CLOCK.with(|clock| clock.set(clock.get() + 61));
    seq(append(&mut service, &first, vec![1]));
}

#[test]
fn append_bytes_are_limited_for_each_log() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    // 16 MiB a minute: the byte rate of a log
    for _ in 0..16 * 1024 * 1024 / im_wire::MAX_ENVELOPE {
        seq(append(&mut service, &log, vec![1; im_wire::MAX_ENVELOPE]));
    }
    let limited = append(&mut service, &log, vec![1; 1024]);
    assert!(matches!(limited.outcome, Outcome::Error(Code::Quota)));
}

#[test]
fn records_older_than_14_days_are_removed() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    seq(append(&mut service, &log, vec![1]));
    CLOCK.with(|clock| clock.set(clock.get() + 14 * DAY + 1));
    seq(append(&mut service, &log, vec![2]));
    let (records, oldest) = fetch(&mut service, &log, 0, 32);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].seq, 2);
    assert_eq!(oldest, 2);
}

#[test]
fn a_full_log_drops_the_oldest_records() {
    let (_dir, mut service) = service();
    service.set_log_limit(10);
    let log = log(&mut service);
    for byte in 0..4u8 {
        seq(append(&mut service, &log, vec![byte; 4]));
    }
    let (records, oldest) = fetch(&mut service, &log, 0, 32);
    let numbers: Vec<u64> = records.iter().map(|r| r.seq).collect();
    assert_eq!(numbers, [3, 4]);
    assert_eq!(oldest, 3);
}

fn join_box(service: &mut QueueService, log: &Log) -> (LogId, Token) {
    let reply = ok(
        service,
        Operation::CreateJoinBox {
            enrollment: Some(ENROLLMENT),
            token: None,
            log: log.id.clone(),
            manage: log.manage.clone(),
        },
    );
    let Reply::JoinBox { join_box, write } = reply else {
        panic!("expected a join box")
    };
    (join_box, write)
}

// The read token of the answer in the tests that do not look at it.
const ANSWER_READ: Token = Fixed([7; 32]);

fn post(
    service: &mut QueueService,
    join_box: &LogId,
    write: &Token,
    bytes: Vec<u8>,
) -> Outcome {
    post_with(service, join_box, write, bytes, &ANSWER_READ)
}

// Posts a request whose answer the holder of `read` can fetch.
fn post_with(
    service: &mut QueueService,
    join_box: &LogId,
    write: &Token,
    bytes: Vec<u8>,
    read: &Token,
) -> Outcome {
    call(
        service,
        Operation::PostJoin {
            join_box: join_box.clone(),
            write: write.clone(),
            request: Blob::new(bytes).unwrap(),
            answer_hash: hash(read),
        },
    )
    .outcome
}

fn answer(
    service: &mut QueueService,
    log: &Log,
    join_box: &LogId,
    number: u64,
    bytes: Vec<u8>,
) -> Outcome {
    call(
        service,
        Operation::Answer {
            log: log.id.clone(),
            manage: log.manage.clone(),
            join_box: join_box.clone(),
            number,
            answer: Blob::new(bytes).unwrap(),
        },
    )
    .outcome
}

fn fetch_answer(
    service: &mut QueueService,
    join_box: &LogId,
    number: u64,
    read: &Token,
) -> Outcome {
    call(
        service,
        Operation::FetchAnswer {
            join_box: join_box.clone(),
            number,
            read: read.clone(),
        },
    )
    .outcome
}

fn close(service: &mut QueueService, log: &Log, join_box: &LogId) {
    ok(
        service,
        Operation::CloseJoinBox {
            log: log.id.clone(),
            manage: log.manage.clone(),
            join_box: join_box.clone(),
        },
    );
}

fn answer_bytes(outcome: Outcome) -> Option<Vec<u8>> {
    match outcome {
        Outcome::Ok(Reply::Answer { answer }) => {
            answer.map(Blob::into_vec)
        }
        other => panic!("expected an answer reply, got {other:?}"),
    }
}

#[test]
fn join_box_accepts_requests_until_closed() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    let posted = post(&mut service, &join_box, &write, vec![1]);
    assert!(matches!(posted, Outcome::Ok(Reply::Posted { number: 1 })));
    let reply = ok(
        &mut service,
        Operation::FetchJoins {
            log: log.id.clone(),
            manage: log.manage.clone(),
            join_box: join_box.clone(),
            after: 0,
        },
    );
    let Reply::Joins { requests } = reply else {
        panic!("expected joins")
    };
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].request.data(), [1]);
    ok(
        &mut service,
        Operation::CloseJoinBox {
            log: log.id.clone(),
            manage: log.manage.clone(),
            join_box: join_box.clone(),
        },
    );
    let closed = post(&mut service, &join_box, &write, vec![2]);
    assert!(matches!(closed, Outcome::Error(Code::Closed)));
}

#[test]
fn join_box_limits() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    let large = post(
        &mut service,
        &join_box,
        &write,
        vec![0; MAX_JOIN_REQUEST + 1],
    );
    assert!(matches!(large, Outcome::Error(Code::Invalid)));
    for byte in 0..64u8 {
        let posted = post(&mut service, &join_box, &write, vec![byte]);
        assert!(matches!(posted, Outcome::Ok(_)));
    }
    let full = post(&mut service, &join_box, &write, vec![200]);
    assert!(matches!(full, Outcome::Error(Code::Quota)));
    let wrong = post(&mut service, &join_box, &Fixed([9; 32]), vec![1]);
    assert!(matches!(wrong, Outcome::Error(Code::Unauthorized)));
}

#[test]
fn answered_requests_do_not_fill_the_box() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    for byte in 0..64u8 {
        let posted = post(&mut service, &join_box, &write, vec![byte]);
        let Outcome::Ok(Reply::Posted { number }) = posted else {
            panic!("expected a number, got {posted:?}");
        };
        let done = answer(&mut service, &log, &join_box, number, vec![9]);
        assert!(matches!(done, Outcome::Ok(Reply::Done)));
    }
    // 64 answered rows still take a new post ...
    for byte in 100..164u8 {
        let posted = post(&mut service, &join_box, &write, vec![byte]);
        assert!(matches!(posted, Outcome::Ok(_)), "{posted:?}");
    }
    // ... and 64 open rows do not.
    let full = post(&mut service, &join_box, &write, vec![200]);
    assert!(matches!(full, Outcome::Error(Code::Quota)));
    // An answer frees a slot.
    let done = answer(&mut service, &log, &join_box, 65, vec![9]);
    assert!(matches!(done, Outcome::Ok(Reply::Done)));
    let posted = post(&mut service, &join_box, &write, vec![201]);
    assert!(matches!(posted, Outcome::Ok(_)), "{posted:?}");
}

#[test]
fn fetch_joins_needs_the_manage_token_of_its_log() {
    let (_dir, mut service) = service();
    let first = log(&mut service);
    let second = log(&mut service);
    let (join_box, _) = join_box(&mut service, &first);
    denied(
        &mut service,
        Operation::FetchJoins {
            log: second.id.clone(),
            manage: second.manage.clone(),
            join_box,
            after: 0,
        },
        Code::Unauthorized,
    );
}

#[test]
fn tokens_are_stored_only_as_hashes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("profile");
    let mut service = QueueService::new(
        Vault::create(&path, PASSWORD)?,
        Some(ENROLLMENT),
    )?;
    let log = log(&mut service);
    let (_, box_write) = join_box(&mut service, &log);
    drop(service);
    let mut vault = Vault::open(&path, PASSWORD)?;
    let tokens = [log.read, log.write, log.manage, box_write, ENROLLMENT];
    vault.transaction(|conn| {
        let mut tables = conn.prepare(
            "SELECT name FROM sqlite_master WHERE type='table'",
        )?;
        let names: Vec<String> = tables
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for name in names {
            let mut rows =
                conn.prepare(&format!("SELECT * FROM {name}"))?;
            let width = rows.column_count();
            let mut found = rows.query([])?;
            while let Some(row) = found.next()? {
                for column in 0..width {
                    if let Ok(bytes) = row.get::<_, Vec<u8>>(column) {
                        for token in &tokens {
                            assert!(bytes
                                .windows(32)
                                .all(|part| part != token.0));
                        }
                    }
                }
            }
        }
        Ok(())
    })
}

#[test]
fn version_one_requests_are_invalid() {
    let text = br#"{"version":1,"request_id":1,"operation":
        {"op":"check_enrollment","enrollment":
        "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE"}}"#;
    assert!(serde_json::from_slice::<Request>(text).is_err());
}

fn reply_size(reply: &Reply) -> usize {
    let response = Response {
        version: PROTOCOL_VERSION,
        request_id: u64::MAX,
        outcome: Outcome::Ok(reply.clone()),
    };
    serde_json::to_vec(&response).unwrap().len() + 4
}

#[test]
fn a_fetch_reply_fits_in_one_frame() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    for _ in 0..8 {
        seq(append(&mut service, &log, vec![7; im_wire::MAX_ENVELOPE]));
    }
    let mut after = 0;
    let mut seen = 0;
    while seen < 8 {
        let reply = ok(
            &mut service,
            Operation::Fetch {
                log: log.id.clone(),
                read: log.read.clone(),
                after,
                limit: 32,
            },
        );
        assert!(reply_size(&reply) <= im_wire::MAX_FRAME);
        let Reply::Records { records, .. } = reply else { panic!() };
        assert!(!records.is_empty());
        seen += records.len();
        after = records.last().unwrap().seq;
    }
}

#[test]
fn a_join_reply_fits_in_one_frame() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    for _ in 0..40 {
        post(&mut service, &join_box, &write, vec![1; MAX_JOIN_REQUEST]);
    }
    let reply = ok(
        &mut service,
        Operation::FetchJoins {
            log: log.id.clone(),
            manage: log.manage.clone(),
            join_box,
            after: 0,
        },
    );
    assert!(reply_size(&reply) <= im_wire::MAX_FRAME);
    let Reply::Joins { requests } = reply else { panic!() };
    assert!(!requests.is_empty());
}

#[test]
fn join_boxes_for_one_log_are_limited() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    for _ in 0..16 {
        join_box(&mut service, &log);
    }
    denied(
        &mut service,
        Operation::CreateJoinBox {
            enrollment: Some(ENROLLMENT),
            token: None,
            log: log.id.clone(),
            manage: log.manage.clone(),
        },
        Code::Quota,
    );
}

#[test]
fn closed_join_boxes_do_not_count_to_the_limit() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    for _ in 0..16 {
        let (join_box, _) = join_box(&mut service, &log);
        ok(
            &mut service,
            Operation::CloseJoinBox {
                log: log.id.clone(),
                manage: log.manage.clone(),
                join_box,
            },
        );
    }
    join_box(&mut service, &log);
}

#[test]
fn the_server_has_a_total_size_limit() {
    let (_dir, mut service) = service();
    service.set_total_limit(10);
    let log = log(&mut service);
    seq(append(&mut service, &log, vec![1; 8]));
    let full = append(&mut service, &log, vec![1; 8]);
    assert!(matches!(full.outcome, Outcome::Error(Code::Quota)));
}

#[test]
fn idle_logs_are_removed_after_eight_weeks() {
    let (_dir, mut service) = service();
    let old = log(&mut service);
    CLOCK.with(|clock| clock.set(clock.get() + 57 * DAY));
    let _fresh = log(&mut service);
    let response = call(
        &mut service,
        Operation::Fetch {
            log: old.id.clone(),
            read: old.read.clone(),
            after: 0,
            limit: 1,
        },
    );
    assert!(matches!(
        response.outcome,
        Outcome::Error(Code::Unauthorized)
    ));
}

#[test]
fn a_database_from_before_groups_still_creates_logs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile");
    let mut vault = Vault::create(&path, PASSWORD).unwrap();
    vault
        .transaction(|conn| {
            conn.execute_batch(
                "CREATE TABLE logs (
                    id BLOB PRIMARY KEY NOT NULL,
                    read_hash BLOB NOT NULL,
                    write_hash BLOB NOT NULL,
                    manage_hash BLOB NOT NULL,
                    epoch INTEGER NOT NULL,
                    next_seq INTEGER NOT NULL DEFAULT 1,
                    touched INTEGER NOT NULL DEFAULT 0
                );",
            )?;
            Ok(())
        })
        .unwrap();
    let mut service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    service.set_clock(clock);
    let created = log(&mut service);
    let reply = ok(
        &mut service,
        Operation::Append {
            log: created.id.clone(),
            write: created.write.clone(),
            record: Blob::new(vec![7; 8]).unwrap(),
            record_hash: None,
        },
    );
    assert!(matches!(reply, Reply::Appended { seq: 1 }));
}

fn append_with_token(
    service: &mut QueueService,
    log: &Log,
    bytes: Vec<u8>,
    token: &Token,
) -> u64 {
    seq(call(
        service,
        Operation::Append {
            log: log.id.clone(),
            write: log.write.clone(),
            record: Blob::new(bytes).unwrap(),
            record_hash: Some(hash(token)),
        },
    ))
}

fn delete(
    service: &mut QueueService,
    log: &Log,
    seq: u64,
    token: &Token,
) -> Response {
    call(
        service,
        Operation::DeleteRecord {
            log: log.id.clone(),
            seq,
            token: token.clone(),
        },
    )
}

fn digest(bytes: &[u8]) -> Hash {
    Fixed(Sha256::digest(bytes).into())
}

const RECORD_TOKEN: Token = Fixed([9; 32]);

#[test]
fn a_record_carries_the_digest_of_its_payload() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    seq(append(&mut service, &log, vec![5, 6]));
    let (records, _) = fetch(&mut service, &log, 0, 32);
    assert_eq!(records[0].digest, digest(&[5, 6]));
}

#[test]
fn the_author_deletes_a_record_with_its_record_token() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let first =
        append_with_token(&mut service, &log, vec![1], &RECORD_TOKEN);
    seq(append(&mut service, &log, vec![2]));
    let reply = delete(&mut service, &log, first, &RECORD_TOKEN);
    assert!(matches!(reply.outcome, Outcome::Ok(Reply::Done)));
    let (records, oldest) = fetch(&mut service, &log, 0, 32);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].seq, first);
    assert!(records[0].payload.is_none());
    assert_eq!(records[0].digest, digest(&[1]));
    assert_eq!(records[1].payload.as_ref().unwrap().data(), [2]);
    assert_eq!(oldest, 1);
}

#[test]
fn the_manage_token_deletes_any_record() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let first = seq(append(&mut service, &log, vec![1]));
    let manage = log.manage.clone();
    let reply = delete(&mut service, &log, first, &manage);
    assert!(matches!(reply.outcome, Outcome::Ok(Reply::Done)));
    let (records, _) = fetch(&mut service, &log, 0, 32);
    assert!(records[0].payload.is_none());
}

#[test]
fn a_wrong_token_cannot_delete() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let first =
        append_with_token(&mut service, &log, vec![1], &RECORD_TOKEN);
    let other = seq(append(&mut service, &log, vec![2]));
    for (number, token) in [
        (first, log.write.clone()),
        (first, log.read.clone()),
        (other, RECORD_TOKEN),
    ] {
        let reply = delete(&mut service, &log, number, &token);
        assert!(matches!(
            reply.outcome,
            Outcome::Error(Code::Unauthorized)
        ));
    }
    let (records, _) = fetch(&mut service, &log, 0, 32);
    assert!(records.iter().all(|record| record.payload.is_some()));
}

#[test]
fn a_deleted_or_trimmed_record_deletes_again_with_done() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let first =
        append_with_token(&mut service, &log, vec![1], &RECORD_TOKEN);
    let manage = log.manage.clone();
    assert!(matches!(
        delete(&mut service, &log, first, &manage).outcome,
        Outcome::Ok(Reply::Done)
    ));
    assert!(matches!(
        delete(&mut service, &log, first, &RECORD_TOKEN).outcome,
        Outcome::Ok(Reply::Done)
    ));
    let second =
        append_with_token(&mut service, &log, vec![2], &RECORD_TOKEN);
    CLOCK.with(|clock| clock.set(clock.get() + 14 * DAY + 1));
    seq(append(&mut service, &log, vec![3]));
    assert!(matches!(
        delete(&mut service, &log, second, &RECORD_TOKEN).outcome,
        Outcome::Ok(Reply::Done)
    ));
}

#[test]
fn an_old_database_gets_the_new_columns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile");
    let mut vault = Vault::create(&path, PASSWORD).unwrap();
    vault
        .transaction(|conn| {
            conn.execute_batch(
                "CREATE TABLE records (
                    log_id BLOB NOT NULL,
                    seq INTEGER NOT NULL,
                    stored_at INTEGER NOT NULL,
                    payload BLOB NOT NULL,
                    PRIMARY KEY(log_id, seq)
                );",
            )?;
            Ok(())
        })
        .unwrap();
    let mut service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    service.set_clock(clock);
    let created = log(&mut service);
    let first =
        append_with_token(&mut service, &created, vec![4], &RECORD_TOKEN);
    let (records, _) = fetch(&mut service, &created, 0, 32);
    assert_eq!(records[0].digest, digest(&[4]));
    let reply = delete(&mut service, &created, first, &RECORD_TOKEN);
    assert!(matches!(reply.outcome, Outcome::Ok(Reply::Done)));
}

#[test]
fn hello_names_the_range_and_the_features() {
    let (_dir, mut service) = service();
    let Reply::Hello { min, max, features } =
        ok(&mut service, Operation::Hello {})
    else {
        panic!("expected hello")
    };
    assert_eq!((min, max), (4, 4));
    assert_eq!(
        features,
        [
            "answers",
            "balance",
            "invite_state",
            "make_right",
            "transfer-v1",
            "watch-v1",
        ]
    );
}

#[test]
fn hello_names_the_range_and_a_sorted_list() {
    let (_dir, mut service) = service();
    let Reply::Hello { min, max, features } =
        ok(&mut service, Operation::Hello {})
    else {
        panic!("expected hello")
    };
    assert_eq!((min, max), (4, 4));
    let mut sorted = features.clone();
    sorted.sort();
    assert_eq!(features, sorted);
}

#[test]
fn an_old_version_gets_upgrade() {
    let (_dir, mut service) = service();
    let old =
        br#"{"version":3,"request_id":5,"operation":{"op":"hello"}}"#;
    let response = service.handle_frame(old).unwrap();
    assert_eq!(response.request_id, 5);
    assert!(matches!(response.outcome, Outcome::Error(Code::Upgrade)));
    let new =
        br#"{"version":5,"request_id":6,"operation":{"op":"hello"}}"#;
    let response = service.handle_frame(new).unwrap();
    assert!(matches!(response.outcome, Outcome::Error(Code::Invalid)));
    let now =
        br#"{"version":4,"request_id":7,"operation":{"op":"hello"}}"#;
    let response = service.handle_frame(now).unwrap();
    assert!(matches!(response.outcome, Outcome::Ok(Reply::Hello { .. })));
}

#[test]
fn an_answer_over_the_limit_is_invalid() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    post(&mut service, &join_box, &write, vec![1]);
    let big = answer(
        &mut service,
        &log,
        &join_box,
        1,
        vec![1; im_wire::MAX_ANSWER + 1],
    );
    assert!(matches!(big, Outcome::Error(Code::Invalid)));
    let fits = answer(
        &mut service,
        &log,
        &join_box,
        1,
        vec![1; im_wire::MAX_ANSWER],
    );
    assert!(matches!(fits, Outcome::Ok(_)));
}

#[test]
fn a_manager_answers_a_request_once() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    post(&mut service, &join_box, &write, vec![1]);
    let done = answer(&mut service, &log, &join_box, 1, vec![9]);
    assert!(matches!(done, Outcome::Ok(Reply::Done)));
    let again = answer(&mut service, &log, &join_box, 1, vec![8]);
    assert!(matches!(again, Outcome::Error(Code::Conflict)));
    let missing = answer(&mut service, &log, &join_box, 2, vec![8]);
    assert!(matches!(missing, Outcome::Error(Code::Invalid)));
    let other = Log { manage: Fixed([9; 32]), ..log_copy(&log) };
    let denied_answer =
        answer(&mut service, &other, &join_box, 1, vec![8]);
    assert!(matches!(denied_answer, Outcome::Error(Code::Unauthorized)));
}

fn log_copy(log: &Log) -> Log {
    Log {
        id: log.id.clone(),
        read: log.read.clone(),
        write: log.write.clone(),
        manage: log.manage.clone(),
    }
}

#[test]
fn the_joiner_reads_its_answer_with_its_token() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    let read = Fixed([21; 32]);
    post_with(&mut service, &join_box, &write, vec![1], &read);
    let before = fetch_answer(&mut service, &join_box, 1, &read);
    assert_eq!(answer_bytes(before), None);
    answer(&mut service, &log, &join_box, 1, vec![5, 6]);
    let after = fetch_answer(&mut service, &join_box, 1, &read);
    assert_eq!(answer_bytes(after), Some(vec![5, 6]));
    let other = fetch_answer(&mut service, &join_box, 1, &Fixed([22; 32]));
    assert!(matches!(other, Outcome::Error(Code::Unauthorized)));
}

#[test]
fn a_closed_box_keeps_its_answer() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    let read = Fixed([21; 32]);
    post_with(&mut service, &join_box, &write, vec![1], &read);
    post_with(&mut service, &join_box, &write, vec![2], &Fixed([23; 32]));
    answer(&mut service, &log, &join_box, 1, vec![5]);
    close(&mut service, &log, &join_box);
    let kept = fetch_answer(&mut service, &join_box, 1, &read);
    assert_eq!(answer_bytes(kept), Some(vec![5]));
    // a request that the manager answers after the close
    answer(&mut service, &log, &join_box, 2, vec![6]);
    let late = fetch_answer(&mut service, &join_box, 2, &Fixed([23; 32]));
    assert_eq!(answer_bytes(late), Some(vec![6]));
    let closed = post(&mut service, &join_box, &write, vec![3]);
    assert!(matches!(closed, Outcome::Error(Code::Closed)));
}

#[test]
fn a_repeated_post_gets_its_first_number() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    let read = Fixed([21; 32]);
    post_with(&mut service, &join_box, &write, vec![1], &read);
    let first = post_with(&mut service, &join_box, &write, vec![2], &read);
    let again = post_with(&mut service, &join_box, &write, vec![2], &read);
    assert!(matches!(first, Outcome::Ok(Reply::Posted { number: 2 })));
    assert!(matches!(again, Outcome::Ok(Reply::Posted { number: 2 })));
    let other = post_with(
        &mut service,
        &join_box,
        &write,
        vec![2],
        &Fixed([22; 32]),
    );
    assert!(matches!(other, Outcome::Error(Code::Conflict)));
    // the answer hash of the first post stays
    answer(&mut service, &log, &join_box, 2, vec![4]);
    let kept = fetch_answer(&mut service, &join_box, 2, &read);
    assert_eq!(answer_bytes(kept), Some(vec![4]));
}

#[test]
fn a_repeated_post_to_a_closed_box_gets_its_first_number() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    let read = Fixed([21; 32]);
    let first = post_with(&mut service, &join_box, &write, vec![1], &read);
    assert!(matches!(first, Outcome::Ok(Reply::Posted { number: 1 })));
    close(&mut service, &log, &join_box);
    let again = post_with(&mut service, &join_box, &write, vec![1], &read);
    assert!(matches!(again, Outcome::Ok(Reply::Posted { number: 1 })));
    let other = post_with(
        &mut service,
        &join_box,
        &write,
        vec![1],
        &Fixed([22; 32]),
    );
    assert!(matches!(other, Outcome::Error(Code::Conflict)));
    // a new request is still refused
    let new = post_with(&mut service, &join_box, &write, vec![2], &read);
    assert!(matches!(new, Outcome::Error(Code::Closed)));
}

#[test]
fn an_answer_counts_in_the_log_limit() {
    let (_dir, mut service) = service();
    service.set_log_limit(10);
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    post(&mut service, &join_box, &write, vec![1]);
    post(&mut service, &join_box, &write, vec![2]);
    seq(append(&mut service, &log, vec![1; 2]));
    // 2 bytes of requests and 2 of a record, so 6 more fit
    let first = answer(&mut service, &log, &join_box, 1, vec![0; 6]);
    assert!(matches!(first, Outcome::Ok(Reply::Done)));
    // the next answer makes room with the oldest record
    let next = answer(&mut service, &log, &join_box, 2, vec![0; 1]);
    assert!(matches!(next, Outcome::Ok(Reply::Done)));
    let (records, _) = fetch(&mut service, &log, 0, 32);
    assert!(records.is_empty());
    // the requests and answers take 9 bytes: a record of 3 is over
    let record = append(&mut service, &log, vec![1; 3]);
    assert!(matches!(record.outcome, Outcome::Error(Code::Quota)));
    // a request is over the limit as well
    let request = post(&mut service, &join_box, &write, vec![0; 3]);
    assert!(matches!(request, Outcome::Error(Code::Quota)));
}

#[test]
fn a_closed_box_loses_its_rows_to_the_sweep_after_fourteen_days() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    post(&mut service, &join_box, &write, vec![1; 100]);
    post(&mut service, &join_box, &write, vec![2; 100]);
    answer(&mut service, &log, &join_box, 1, vec![3; 50]);
    close(&mut service, &log, &join_box);
    assert_eq!(service.stats().unwrap().stored_bytes, 250);
    CLOCK.with(|clock| clock.set(clock.get() + 14 * DAY - 1));
    other_log(&mut service);
    assert_eq!(service.stats().unwrap().stored_bytes, 250);
    CLOCK.with(|clock| clock.set(clock.get() + 2));
    // no fetch of the box: the pass of a new log removes the rows
    other_log(&mut service);
    assert_eq!(service.stats().unwrap().stored_bytes, 0);
}

fn other_log(service: &mut QueueService) {
    ok(
        service,
        Operation::CreateLog {
            enrollment: Some(ENROLLMENT),
            token: None,
            read_hash: hash(&Fixed([12; 32])),
            write_hash: hash(&Fixed([13; 32])),
            manage_hash: hash(&Fixed([14; 32])),
            kind: None,
        },
    );
}

#[test]
fn stale_answers_in_another_box_do_not_block_an_answer() {
    let (_dir, mut service) = service();
    service.set_log_limit(100);
    let log = log(&mut service);
    let (old_box, old_write) = join_box(&mut service, &log);
    post(&mut service, &old_box, &old_write, vec![1]);
    answer(&mut service, &log, &old_box, 1, vec![0; 90]);
    close(&mut service, &log, &old_box);
    CLOCK.with(|clock| clock.set(clock.get() + 14 * DAY + 1));
    let (join_box, write) = join_box(&mut service, &log);
    post(&mut service, &join_box, &write, vec![2]);
    let done = answer(&mut service, &log, &join_box, 1, vec![0; 90]);
    assert!(matches!(done, Outcome::Ok(Reply::Done)));
}

#[test]
fn an_answer_goes_after_fourteen_days() {
    let (_dir, mut service) = service();
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    let read = Fixed([21; 32]);
    post_with(&mut service, &join_box, &write, vec![1], &read);
    // the days run from the answer, not from the post
    CLOCK.with(|clock| clock.set(clock.get() + 10 * DAY));
    answer(&mut service, &log, &join_box, 1, vec![5]);
    CLOCK.with(|clock| clock.set(clock.get() + 14 * DAY - 1));
    let kept = fetch_answer(&mut service, &join_box, 1, &read);
    assert_eq!(answer_bytes(kept), Some(vec![5]));
    CLOCK.with(|clock| clock.set(clock.get() + 2));
    let gone = fetch_answer(&mut service, &join_box, 1, &read);
    assert!(matches!(gone, Outcome::Error(Code::Unauthorized)));
}

#[test]
fn a_log_full_of_records_still_takes_a_request_and_an_answer() {
    let (_dir, mut service) = service();
    service.set_log_limit(20);
    let log = log(&mut service);
    let (join_box, write) = join_box(&mut service, &log);
    for byte in 0..5u8 {
        seq(append(&mut service, &log, vec![byte; 4]));
    }
    // 20 bytes of records fill the log
    let posted = post(&mut service, &join_box, &write, vec![1; 2]);
    assert!(matches!(posted, Outcome::Ok(Reply::Posted { number: 1 })));
    let done = answer(&mut service, &log, &join_box, 1, vec![0; 6]);
    assert!(matches!(done, Outcome::Ok(Reply::Done)));
    // 8 bytes of request and answer: 12 bytes of records are left
    let (records, oldest) = fetch(&mut service, &log, 0, 32);
    let numbers: Vec<u64> = records.iter().map(|r| r.seq).collect();
    assert_eq!(numbers, [3, 4, 5]);
    assert_eq!(oldest, 3);
    // a request that would pass the limit with no record is refused
    let big = post(&mut service, &join_box, &write, vec![2; 13]);
    assert!(matches!(big, Outcome::Error(Code::Quota)));
}

#[test]
fn handle_frame_answers_an_unknown_operation() {
    let (_dir, mut service) = service();
    let frame =
        br#"{"version":4,"request_id":7,"operation":{"kind":"no_such"}}"#;
    let response = service.handle_frame(frame).unwrap();
    assert_eq!(response.request_id, 7);
    assert!(matches!(response.outcome, Outcome::Error(Code::Invalid)));
}
