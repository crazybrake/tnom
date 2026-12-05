//! The transfer log: a one-time log for a large object that drops no
//! record, refuses when it is full, and goes after seven days.
use im_core::vault::Vault;
use im_server::objects::StoreSettings;
use im_server::QueueService;
use im_wire::{
    Blob, Code, Fixed, Hash, LogId, LogKind, Operation, Outcome, Reply,
    Request, Response, Token, PROTOCOL_VERSION,
};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use tempfile::TempDir;

const PASSWORD: &[u8] = b"transfer test password";
const ENROLLMENT: Token = Fixed([1; 32]);
const DAY: u64 = 24 * 60 * 60;

thread_local! {
    static CLOCK: Cell<u64> = const { Cell::new(1_800_000_000) };
}

fn clock() -> u64 {
    CLOCK.with(Cell::get)
}

fn later(seconds: u64) {
    CLOCK.with(|clock| clock.set(clock.get() + seconds));
}

fn service(settings: StoreSettings) -> (TempDir, QueueService) {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    let mut service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    service.set_clock(clock);
    service.set_store_settings(settings);
    (dir, service)
}

fn small(log: u64, rate: u64, total: u64) -> StoreSettings {
    StoreSettings {
        transfer_log_bytes: log,
        transfer_rate_bytes: rate,
        total_bytes: total,
        ..StoreSettings::default()
    }
}

fn call(service: &mut QueueService, operation: Operation) -> Outcome {
    let response: Response = service.handle(Request {
        version: PROTOCOL_VERSION,
        request_id: 1,
        operation,
    });
    response.outcome
}

fn hash(token: &Token) -> Hash {
    Fixed(Sha256::digest(token.0).into())
}

struct Log {
    id: LogId,
    read: Token,
    write: Token,
}

fn log(service: &mut QueueService, kind: Option<LogKind>) -> Log {
    let (read, write, manage) =
        (Fixed([2; 32]), Fixed([3; 32]), Fixed([4; 32]));
    let outcome = call(
        service,
        Operation::CreateLog {
            enrollment: Some(ENROLLMENT),
            token: None,
            read_hash: hash(&read),
            write_hash: hash(&write),
            manage_hash: hash(&manage),
            kind,
        },
    );
    let Outcome::Ok(Reply::Log { log }) = outcome else {
        panic!("no log: {outcome:?}")
    };
    Log { id: log, read, write }
}

fn append(service: &mut QueueService, log: &Log, size: usize) -> Outcome {
    call(
        service,
        Operation::Append {
            log: log.id.clone(),
            write: log.write.clone(),
            record: Blob::new(vec![7; size]).unwrap(),
            record_hash: None,
        },
    )
}

fn appended(outcome: Outcome) -> bool {
    matches!(outcome, Outcome::Ok(Reply::Appended { .. }))
}

fn quota(outcome: Outcome) -> bool {
    matches!(outcome, Outcome::Error(Code::Quota))
}

fn seqs(service: &mut QueueService, log: &Log) -> Result<Vec<u64>, Code> {
    match call(
        service,
        Operation::Fetch {
            log: log.id.clone(),
            read: log.read.clone(),
            after: 0,
            limit: 1000,
        },
    ) {
        Outcome::Ok(Reply::Records { records, .. }) => {
            Ok(records.iter().map(|r| r.seq).collect())
        }
        Outcome::Error(code) => Err(code),
        other => panic!("{other:?}"),
    }
}

const MIB: u64 = 1 << 20;

// What `n` records of `size` bytes count in the limits of a transfer log.
fn charged(n: u64, size: u64) -> u64 {
    n * (size + im_server::objects::RECORD_CHARGE)
}

#[test]
fn hello_lists_the_transfer_feature() {
    let (_dir, mut service) = service(StoreSettings::default());
    let Outcome::Ok(Reply::Hello { features, .. }) =
        call(&mut service, Operation::Hello {})
    else {
        panic!()
    };
    assert!(features.contains(&"transfer-v1".to_owned()));
    let mut sorted = features.clone();
    sorted.sort();
    assert_eq!(features, sorted);
}

#[test]
fn a_full_transfer_log_refuses_and_keeps_its_records() {
    let size = charged(3, 1000);
    let (_dir, mut service) = service(small(size, 64 * MIB, 64 * MIB));
    let log = log(&mut service, Some(LogKind::Transfer));
    for _ in 0..3 {
        assert!(appended(append(&mut service, &log, 1000)));
    }
    assert!(quota(append(&mut service, &log, 1000)));
    assert_eq!(seqs(&mut service, &log), Ok(vec![1, 2, 3]));
}

#[test]
fn a_transfer_log_has_no_append_count_limit() {
    let (_dir, mut service) = service(small(64 * MIB, 64 * MIB, 64 * MIB));
    let log = log(&mut service, Some(LogKind::Transfer));
    for _ in 0..400 {
        assert!(appended(append(&mut service, &log, 10)));
    }
}

#[test]
fn a_transfer_log_keeps_its_byte_rate() {
    let rate = charged(2, 1000);
    let (_dir, mut service) = service(small(64 * MIB, rate, 64 * MIB));
    let log = log(&mut service, Some(LogKind::Transfer));
    assert!(appended(append(&mut service, &log, 1000)));
    assert!(appended(append(&mut service, &log, 1000)));
    assert!(quota(append(&mut service, &log, 1000)));
    later(61);
    assert!(appended(append(&mut service, &log, 1000)));
}

#[test]
fn a_transfer_log_keeps_records_past_fourteen_days_of_chat_retention() {
    let (_dir, mut service) = service(StoreSettings::default());
    let log = log(&mut service, Some(LogKind::Transfer));
    assert!(appended(append(&mut service, &log, 10)));
    later(6 * DAY);
    assert!(appended(append(&mut service, &log, 10)));
    assert_eq!(seqs(&mut service, &log), Ok(vec![1, 2]));
}

#[test]
fn a_transfer_log_goes_after_seven_days() {
    let (_dir, mut service) = service(StoreSettings::default());
    let transfer = log(&mut service, Some(LogKind::Transfer));
    assert!(appended(append(&mut service, &transfer, 10)));
    later(7 * DAY + 1);
    let _ = log(&mut service, None);
    assert_eq!(seqs(&mut service, &transfer), Err(Code::Unauthorized));
}

#[test]
fn a_full_server_refuses_a_transfer_append() {
    // the total counts payloads; a transfer record adds its charge
    let total = 2000 + im_server::objects::RECORD_CHARGE + 600;
    let (_dir, mut service) = service(small(64 * MIB, 64 * MIB, total));
    let transfer = log(&mut service, Some(LogKind::Transfer));
    let chat = log(&mut service, None);
    assert!(appended(append(&mut service, &transfer, 2000)));
    assert!(quota(append(&mut service, &transfer, 2000)));
    assert!(appended(append(&mut service, &chat, 500)));
}

#[test]
fn a_chat_log_keeps_its_rules() {
    let (_dir, mut service) = service(StoreSettings::default());
    let chat = log(&mut service, None);
    for _ in 0..300 {
        assert!(appended(append(&mut service, &chat, 10)));
    }
    assert!(quota(append(&mut service, &chat, 10)));
}

#[test]
fn objects_names_the_endpoint() {
    let (_dir, mut service) = service(StoreSettings::default());
    let outcome = call(&mut service, Operation::Objects {});
    assert!(matches!(
        outcome,
        Outcome::Ok(Reply::Objects { endpoint: None })
    ));
    service.set_store_settings(StoreSettings {
        endpoint: Some("gw.example.org:7444".into()),
        ..StoreSettings::default()
    });
    let Outcome::Ok(Reply::Objects { endpoint }) =
        call(&mut service, Operation::Objects {})
    else {
        panic!()
    };
    assert_eq!(endpoint.as_deref(), Some("gw.example.org:7444"));
}

#[test]
fn an_old_database_opens_with_chat_logs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile");
    let old = {
        let vault = Vault::create(&path, PASSWORD).unwrap();
        let mut service =
            QueueService::new(vault, Some(ENROLLMENT)).unwrap();
        service.set_clock(clock);
        let old = log(&mut service, None);
        assert!(appended(append(&mut service, &old, 10)));
        old
    };
    {
        let mut vault = Vault::open(&path, PASSWORD).unwrap();
        vault
            .transaction(|c| {
                c.execute_batch(
                    "DROP INDEX logs_kind_created;
                     ALTER TABLE logs DROP COLUMN kind;
                     ALTER TABLE logs DROP COLUMN created;
                     PRAGMA user_version = 0;",
                )?;
                Ok(())
            })
            .unwrap();
    }
    let vault = Vault::open(&path, PASSWORD).unwrap();
    let mut service = QueueService::new(vault, None).unwrap();
    service.set_clock(clock);
    assert_eq!(seqs(&mut service, &old), Ok(vec![1]));
    // a chat log keeps its rules: 300 appends in each minute
    for _ in 0..299 {
        assert!(appended(append(&mut service, &old, 10)));
    }
    assert!(quota(append(&mut service, &old, 10)));
}

fn expired_transfer() -> (TempDir, QueueService, Log) {
    let (dir, mut service) = service(StoreSettings::default());
    let transfer = log(&mut service, Some(LogKind::Transfer));
    assert!(appended(append(&mut service, &transfer, 10)));
    later(7 * DAY + 1);
    (dir, service, transfer)
}

#[test]
fn an_append_after_seven_days_finds_no_log() {
    let (_dir, mut service, transfer) = expired_transfer();
    let outcome = append(&mut service, &transfer, 10);
    assert!(matches!(outcome, Outcome::Error(Code::Unauthorized)));
}

#[test]
fn a_fetch_after_seven_days_finds_no_log() {
    let (_dir, mut service, transfer) = expired_transfer();
    assert_eq!(seqs(&mut service, &transfer), Err(Code::Unauthorized));
}

#[test]
fn an_expired_transfer_log_frees_its_room_for_a_chat() {
    let total = 2500 + im_server::objects::RECORD_CHARGE;
    let (_dir, mut service) = service(small(64 * MIB, 64 * MIB, total));
    let chat = log(&mut service, None);
    let transfer = log(&mut service, Some(LogKind::Transfer));
    assert!(appended(append(&mut service, &transfer, 2500)));
    assert!(quota(append(&mut service, &chat, 2000)));
    later(7 * DAY + 1);
    assert!(appended(append(&mut service, &chat, 2000)));
}

#[test]
fn a_join_box_on_a_transfer_log_is_refused() {
    let (_dir, mut service) = service(StoreSettings::default());
    let transfer = log(&mut service, Some(LogKind::Transfer));
    let outcome = call(
        &mut service,
        Operation::CreateJoinBox {
            enrollment: Some(ENROLLMENT),
            token: None,
            log: transfer.id.clone(),
            manage: Fixed([4; 32]),
        },
    );
    assert!(matches!(outcome, Outcome::Error(Code::Invalid)));
}

#[test]
fn an_empty_record_counts_against_the_rate() {
    // each record counts at least RECORD_CHARGE bytes
    let rate = 3 * im_server::objects::RECORD_CHARGE;
    let (_dir, mut service) = service(small(64 * MIB, rate, 64 * MIB));
    let transfer = log(&mut service, Some(LogKind::Transfer));
    for _ in 0..3 {
        assert!(appended(append(&mut service, &transfer, 0)));
    }
    assert!(quota(append(&mut service, &transfer, 0)));
}

#[test]
fn transfer_logs_leave_room_for_chats() {
    let settings = StoreSettings {
        transfer_total_bytes: charged(2, 1000),
        ..StoreSettings::default()
    };
    let (_dir, mut service) = service(settings);
    let first = log(&mut service, Some(LogKind::Transfer));
    let second = log(&mut service, Some(LogKind::Transfer));
    let chat = log(&mut service, None);
    assert!(appended(append(&mut service, &first, 1000)));
    assert!(appended(append(&mut service, &second, 1000)));
    assert!(quota(append(&mut service, &second, 1000)));
    assert!(quota(append(&mut service, &first, 1000)));
    assert!(appended(append(&mut service, &chat, 100_000)));
}

#[test]
fn the_transfer_reserve_defaults_to_half_of_the_total() {
    let settings = StoreSettings::default();
    assert_eq!(settings.transfer_total_bytes, 4 << 30);
    assert_eq!(settings.total_bytes, 8 << 30);
}

#[test]
fn stats_count_logs_records_and_activity() {
    let (_dir, mut service) = service(StoreSettings::default());
    // one log last used 40 days ago, one 10 days ago
    let _old = log(&mut service, None);
    later(30 * DAY);
    let _middle = log(&mut service, None);
    later(10 * DAY);
    let chat_a = log(&mut service, None);
    let _chat_b = log(&mut service, Some(LogKind::Chat));
    let transfer = log(&mut service, Some(LogKind::Transfer));
    assert!(appended(append(&mut service, &chat_a, 10)));
    assert!(appended(append(&mut service, &chat_a, 10)));
    assert!(appended(append(&mut service, &transfer, 10)));
    let stats = service.stats().unwrap();
    assert_eq!((stats.chat_logs, stats.transfer_logs), (4, 1));
    assert_eq!(stats.stored_records, 3);
    // `touched` is the time of the last read or write: 3 logs today,
    // 1 at 10 days, 1 at 40 days
    assert_eq!((stats.active_logs_7d, stats.active_logs_30d), (3, 4));
    let today = stats.daily.last().unwrap();
    assert_eq!((today.new_logs, today.appends), (3, 3));
}
