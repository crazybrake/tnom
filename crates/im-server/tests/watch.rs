//! The check of `watch` in the service, and the logs that a request
//! wrote; the wait itself is in the connection layer of tnomd.
use im_core::vault::Vault;
use im_server::QueueService;
use im_wire::{
    Blob, Code, Fixed, Hash, LogId, Operation, Outcome, Reply, Request,
    Token, WatchLog, MAX_WATCH_LOGS, PROTOCOL_VERSION,
};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const PASSWORD: &[u8] = b"watch test password";
const ENROLLMENT: Token = Fixed([1; 32]);

fn service() -> (TempDir, QueueService) {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    let service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    (dir, service)
}

fn call(service: &mut QueueService, operation: Operation) -> Outcome {
    service
        .handle(Request {
            version: PROTOCOL_VERSION,
            request_id: 1,
            operation,
        })
        .outcome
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
            kind: None,
        },
    );
    let Outcome::Ok(Reply::Log { log }) = outcome else { panic!() };
    Log { id: log, read, write, manage }
}

fn append(service: &mut QueueService, log: &Log) {
    let outcome = call(
        service,
        Operation::Append {
            log: log.id.clone(),
            write: log.write.clone(),
            record: Blob::new(vec![7; 10]).unwrap(),
            record_hash: None,
        },
    );
    assert!(matches!(outcome, Outcome::Ok(Reply::Appended { .. })));
}

fn entry(log: &Log, after: u64) -> WatchLog {
    WatchLog { log: log.id.clone(), read: log.read.clone(), after }
}

fn watch(service: &mut QueueService, logs: Vec<WatchLog>) -> Outcome {
    call(service, Operation::Watch { logs, wait: 30 })
}

fn changed(outcome: Outcome) -> Vec<LogId> {
    match outcome {
        Outcome::Ok(Reply::Changed { logs }) => logs,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_watch_names_a_log_with_news() {
    let (_dir, mut service) = service();
    let (a, b) = (log(&mut service), log(&mut service));
    append(&mut service, &a);
    append(&mut service, &a);
    let logs =
        changed(watch(&mut service, vec![entry(&a, 1), entry(&b, 0)]));
    assert_eq!(logs, vec![a.id.clone()]);
}

#[test]
fn a_watch_with_no_news_is_empty() {
    let (_dir, mut service) = service();
    let a = log(&mut service);
    append(&mut service, &a);
    assert!(changed(watch(&mut service, vec![entry(&a, 1)])).is_empty());
}

#[test]
fn a_gone_log_is_news() {
    let (_dir, mut service) = service();
    let gone =
        WatchLog { log: Fixed([9; 32]), read: Fixed([9; 32]), after: 0 };
    assert_eq!(
        changed(watch(&mut service, vec![gone])),
        vec![Fixed([9; 32])]
    );
}

#[test]
fn a_wrong_read_token_is_unauthorized() {
    let (_dir, mut service) = service();
    let a = log(&mut service);
    let mut bad = entry(&a, 0);
    bad.read = Fixed([8; 32]);
    let outcome = watch(&mut service, vec![bad]);
    assert!(matches!(outcome, Outcome::Error(Code::Unauthorized)));
}

#[test]
fn too_many_logs_or_a_long_wait_are_invalid() {
    let (_dir, mut service) = service();
    let a = log(&mut service);
    let many = vec![entry(&a, 0); MAX_WATCH_LOGS + 1];
    assert!(matches!(
        watch(&mut service, many),
        Outcome::Error(Code::Invalid)
    ));
    let long = Operation::Watch { logs: vec![entry(&a, 0)], wait: 61 };
    assert!(matches!(
        call(&mut service, long),
        Outcome::Error(Code::Invalid)
    ));
}

#[test]
fn an_append_notes_its_log() {
    let (_dir, mut service) = service();
    let a = log(&mut service);
    let _ = service.take_written();
    append(&mut service, &a);
    assert_eq!(service.take_written(), vec![a.id.clone()]);
    assert!(service.take_written().is_empty());
    let _ = watch(&mut service, vec![entry(&a, 0)]);
    assert!(service.take_written().is_empty());
}

#[test]
fn a_join_post_notes_the_log_of_its_box() {
    let (_dir, mut service) = service();
    let a = log(&mut service);
    let outcome = call(
        &mut service,
        Operation::CreateJoinBox {
            enrollment: Some(ENROLLMENT),
            token: None,
            log: a.id.clone(),
            manage: a.manage.clone(),
        },
    );
    let Outcome::Ok(Reply::JoinBox { join_box, write }) = outcome else {
        panic!("{outcome:?}")
    };
    let _ = service.take_written();
    let posted = call(
        &mut service,
        Operation::PostJoin {
            join_box,
            write,
            request: Blob::new(vec![1; 10]).unwrap(),
            answer_hash: hash(&Fixed([7; 32])),
        },
    );
    assert!(matches!(posted, Outcome::Ok(_)), "{posted:?}");
    assert_eq!(service.take_written(), vec![a.id.clone()]);
}

#[test]
fn hello_lists_watch() {
    let (_dir, mut service) = service();
    let Outcome::Ok(Reply::Hello { features, .. }) =
        call(&mut service, Operation::Hello {})
    else {
        panic!()
    };
    assert!(features.contains(&"watch-v1".to_owned()));
}
