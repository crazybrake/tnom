use im_core::vault::Vault;
use im_server::{access::AccessSettings, QueueService};
use im_token::{blind, finalize_batch, BlindState};
use im_wire::{
    AccessToken, Blinded, Blob, Code, Evaluated, Fixed, Hash, KeyId,
    LogId, Operation, Outcome, Proof, PublicKey, Reply, Request, Token,
    TokenKind, PROTOCOL_VERSION,
};
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use tempfile::TempDir;

const PASSWORD: &[u8] = b"access test password";
const ENROLLMENT: Token = Fixed([1; 32]);
const START: u64 = 1_800_000_000;
const PERIOD: u64 = 100;

// Each test runs in its own thread, so each test has its own clock.
thread_local! {
    static CLOCK: Cell<u64> = const { Cell::new(START) };
}

fn clock() -> u64 {
    CLOCK.with(Cell::get)
}

fn at(now: u64) {
    CLOCK.with(|clock| clock.set(now));
}

fn service() -> (TempDir, QueueService) {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    let mut service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    service.set_clock(clock);
    service.set_access_settings(AccessSettings {
        key_period: PERIOD,
        ..Default::default()
    });
    (dir, service)
}

fn call(service: &mut QueueService, operation: Operation) -> Outcome {
    service
        .handle(Request {
            version: PROTOCOL_VERSION,
            request_id: 4,
            operation,
        })
        .outcome
}

fn ok(service: &mut QueueService, operation: Operation) -> Reply {
    match call(service, operation) {
        Outcome::Ok(reply) => reply,
        Outcome::Error(code) => panic!("operation failed: {code:?}"),
    }
}

fn denied(service: &mut QueueService, operation: Operation, code: Code) {
    match call(service, operation) {
        Outcome::Error(actual) => assert_eq!(actual, code),
        Outcome::Ok(_) => panic!("operation unexpectedly accepted"),
    }
}

fn hash(token: &Token) -> Hash {
    Fixed(Sha256::digest(token.0).into())
}

fn blinds(count: usize) -> (Vec<Blinded>, Vec<BlindState>) {
    (0..count).map(|_| blind(&mut OsRng).unwrap()).unzip()
}

fn public(service: &mut QueueService, id: &KeyId) -> PublicKey {
    let Reply::TokenKeys { keys } = ok(service, Operation::TokenKeys {})
    else {
        panic!("expected token keys")
    };
    let key = keys.into_iter().find(|key| key.id == *id).unwrap();
    assert_eq!(key.public.id(), *id, "the ID is the hash of the key");
    key.public
}

fn unblind(
    service: &mut QueueService,
    states: Vec<BlindState>,
    evaluated: &[Evaluated],
    proof: &Proof,
    key: KeyId,
) -> Vec<AccessToken> {
    let public = public(service, &key);
    finalize_batch(states, evaluated, proof, &public)
        .unwrap()
        .into_iter()
        .map(|token| AccessToken { key, token })
        .collect()
}

fn issued(
    service: &mut QueueService,
    reply: Reply,
    states: Vec<BlindState>,
) -> Vec<AccessToken> {
    let Reply::Issued { evaluated, proof, key } = reply else {
        panic!("expected issued tokens")
    };
    unblind(service, states, &evaluated, &proof, key)
}

// A voucher registration with `count` chat tokens.
fn register(
    service: &mut QueueService,
    count: usize,
) -> (Token, Vec<AccessToken>) {
    let right = service.add_voucher().unwrap();
    let secret = Fixed(rand::random());
    let (blinded, states) = blinds(count);
    let reply = ok(
        service,
        Operation::Redeem { right, secret: secret.clone(), blinded },
    );
    let Reply::Registered { evaluated, proof, key } = reply else {
        panic!("expected a registration")
    };
    (secret, unblind(service, states, &evaluated, &proof, key))
}

struct Log {
    id: LogId,
    read: Token,
    write: Token,
    manage: Token,
}

fn create_log(
    enrollment: Option<Token>,
    token: Option<AccessToken>,
) -> Operation {
    Operation::CreateLog {
        enrollment,
        token,
        read_hash: hash(&Fixed([2; 32])),
        write_hash: hash(&Fixed([3; 32])),
        manage_hash: hash(&Fixed([4; 32])),
    }
}

fn log_of(reply: Reply) -> Log {
    let Reply::Log { log } = reply else { panic!("expected a log") };
    Log {
        id: log,
        read: Fixed([2; 32]),
        write: Fixed([3; 32]),
        manage: Fixed([4; 32]),
    }
}

fn paid_log(service: &mut QueueService, token: AccessToken) -> Log {
    log_of(ok(service, create_log(None, Some(token))))
}

fn join_box(
    enrollment: Option<Token>,
    token: Option<AccessToken>,
    log: &Log,
) -> Operation {
    Operation::CreateJoinBox {
        enrollment,
        token,
        log: log.id.clone(),
        manage: log.manage.clone(),
    }
}

fn fetch(log: &Log) -> Operation {
    Operation::Fetch {
        log: log.id.clone(),
        read: log.read.clone(),
        after: 0,
        limit: 8,
    }
}

fn delete_log(log: &Log, manage: Token, blinded: Blinded) -> Operation {
    Operation::DeleteLog { log: log.id.clone(), manage, blinded }
}

fn forged(token: &AccessToken) -> AccessToken {
    let mut token = token.clone();
    token.token.output[0] ^= 1;
    token
}

#[test]
fn a_right_makes_a_registration_once() {
    let (dir, mut service) = service();
    let right = service.add_voucher().unwrap();
    let secret: Token = Fixed([7; 32]);
    let redeem = |count| Operation::Redeem {
        right: right.clone(),
        secret: secret.clone(),
        blinded: blinds(count).0,
    };
    // the first batch of 50 and one token for the self group
    denied(&mut service, redeem(52), Code::Invalid);
    denied(&mut service, redeem(0), Code::Invalid);
    let (blinded, states) = blinds(51);
    let reply = ok(
        &mut service,
        Operation::Redeem {
            right: right.clone(),
            secret: secret.clone(),
            blinded,
        },
    );
    let Reply::Registered { evaluated, proof, key } = reply else {
        panic!("expected a registration")
    };
    let chat = unblind(&mut service, states, &evaluated, &proof, key);
    assert_eq!(chat.len(), 51);
    let again = Operation::Redeem {
        right: right.clone(),
        secret: Fixed([8; 32]),
        blinded: blinds(1).0,
    };
    denied(&mut service, again, Code::Conflict);
    let unknown = Operation::Redeem {
        right: Fixed([9; 32]),
        secret: Fixed([8; 32]),
        blinded: blinds(1).0,
    };
    denied(&mut service, unknown, Code::Unauthorized);

    let issue = |secret: &Token, kind, count| Operation::Issue {
        secret: secret.clone(),
        kind,
        blinded: blinds(count).0,
    };
    let (blinded, states) = blinds(50);
    let reply = ok(
        &mut service,
        Operation::Issue {
            secret: secret.clone(),
            kind: TokenKind::Chat,
            blinded,
        },
    );
    let more = issued(&mut service, reply, states);
    assert_eq!(more.len(), 50);
    assert_eq!(more[0].key, key);
    denied(
        &mut service,
        issue(&secret, TokenKind::Chat, 51),
        Code::Invalid,
    );
    denied(
        &mut service,
        issue(&Fixed([8; 32]), TokenKind::Chat, 1),
        Code::Unauthorized,
    );
    let reply = ok(&mut service, issue(&secret, TokenKind::Invite, 1));
    let Reply::Issued { key: invite, .. } = reply else {
        panic!("expected issued tokens")
    };
    assert_ne!(invite, key, "each kind has its own key");

    drop(service);
    let path = dir.path().join("profile");
    let mut vault = Vault::open(&path, PASSWORD).unwrap();
    let secrets = [right.0, secret.0];
    vault
        .transaction(|conn| {
            for table in ["rights", "registrations"] {
                let mut rows =
                    conn.prepare(&format!("SELECT hash FROM {table}"))?;
                let found: Vec<Vec<u8>> = rows
                    .query_map([], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                assert_eq!(found.len(), 1);
                assert!(secrets.iter().all(|s| found[0] != s));
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn a_token_is_spent_once() {
    let (_dir, mut service) = service();
    let (_, tokens) = register(&mut service, 4);
    denied(
        &mut service,
        create_log(None, Some(forged(&tokens[0]))),
        Code::Unauthorized,
    );
    denied(
        &mut service,
        create_log(Some(ENROLLMENT), Some(tokens[0].clone())),
        Code::Invalid,
    );
    denied(&mut service, create_log(None, None), Code::Invalid);
    let log = paid_log(&mut service, tokens[0].clone());
    denied(
        &mut service,
        create_log(None, Some(tokens[0].clone())),
        Code::Conflict,
    );
    // a failed operation does not spend its token
    let wrong = Log { manage: Fixed([5; 32]), ..log };
    denied(
        &mut service,
        join_box(None, Some(tokens[1].clone()), &wrong),
        Code::Unauthorized,
    );
    let _ = paid_log(&mut service, tokens[1].clone());
    // two copies in one exchange: the whole call is refused
    let twice = Operation::Exchange {
        kind: TokenKind::Chat,
        tokens: vec![tokens[2].clone(), tokens[2].clone()],
        blinded: blinds(2).0,
    };
    denied(&mut service, twice, Code::Conflict);
    let _ = paid_log(&mut service, tokens[2].clone());
    // a chat token does not pay for invitations
    let other = Operation::Exchange {
        kind: TokenKind::Invite,
        tokens: vec![tokens[3].clone()],
        blinded: blinds(1).0,
    };
    denied(&mut service, other, Code::Unauthorized);
}

#[test]
fn an_old_key_token_is_refused() {
    let (_dir, mut service) = service();
    let (_, tokens) = register(&mut service, 3);
    let old = tokens[0].key;
    at(START + PERIOD + PERIOD / 2);
    let _ = paid_log(&mut service, tokens[0].clone());
    at(START + 2 * PERIOD);
    denied(
        &mut service,
        create_log(None, Some(tokens[1].clone())),
        Code::Expired,
    );
    // three periods on, the key and its spent set are gone
    at(START + 3 * PERIOD);
    let Reply::TokenKeys { keys } =
        ok(&mut service, Operation::TokenKeys {})
    else {
        panic!("expected token keys")
    };
    assert!(keys.iter().all(|key| key.id != old));
    assert!(keys.iter().any(|key| key.kind == TokenKind::Chat));
    assert!(keys.iter().any(|key| key.kind == TokenKind::Invite));
    denied(
        &mut service,
        create_log(None, Some(tokens[2].clone())),
        Code::Expired,
    );
}

#[test]
fn a_log_paid_by_a_token_takes_join_boxes() {
    let (_dir, mut service) = service();
    let (_, tokens) = register(&mut service, 2);
    let log = paid_log(&mut service, tokens[0].clone());
    for _ in 0..2 {
        let reply = ok(&mut service, join_box(None, None, &log));
        assert!(matches!(reply, Reply::JoinBox { .. }));
    }
    let wrong = Log { manage: Fixed([5; 32]), ..log };
    denied(&mut service, join_box(None, None, &wrong), Code::Unauthorized);

    let free =
        log_of(ok(&mut service, create_log(Some(ENROLLMENT), None)));
    denied(&mut service, join_box(None, None, &free), Code::Unauthorized);
    let reply =
        ok(&mut service, join_box(None, Some(tokens[1].clone()), &free));
    assert!(matches!(reply, Reply::JoinBox { .. }));
    denied(
        &mut service,
        join_box(None, Some(tokens[1].clone()), &free),
        Code::Conflict,
    );
}

#[test]
fn a_delete_refunds_once() {
    let (_dir, mut service) = service();
    let (_, tokens) = register(&mut service, 1);
    let log = paid_log(&mut service, tokens[0].clone());
    let Reply::JoinBox { join_box: id, write } =
        ok(&mut service, join_box(None, None, &log))
    else {
        panic!("expected a join box")
    };
    let append = Operation::Append {
        log: log.id.clone(),
        write: log.write.clone(),
        record: Blob::new(vec![1; 16]).unwrap(),
        record_hash: None,
    };
    let _ = ok(&mut service, append);
    let post = |request: u8| Operation::PostJoin {
        join_box: id.clone(),
        write: write.clone(),
        request: Blob::new(vec![request; 16]).unwrap(),
    };
    let _ = ok(&mut service, post(1));

    let (blinded, states) = blinds(1);
    let other = delete_log(&log, Fixed([5; 32]), blinded[0].clone());
    denied(&mut service, other, Code::Unauthorized);
    let _ = ok(&mut service, fetch(&log));
    let reply = ok(
        &mut service,
        delete_log(&log, log.manage.clone(), blinded[0].clone()),
    );
    let Reply::Refunded { evaluated, proof, key } = reply else {
        panic!("expected a refund")
    };
    let refund = unblind(&mut service, states, &[evaluated], &proof, key);
    denied(
        &mut service,
        delete_log(&log, log.manage.clone(), blinds(1).0[0].clone()),
        Code::Unauthorized,
    );
    denied(&mut service, fetch(&log), Code::Unauthorized);
    denied(&mut service, post(2), Code::Unauthorized);
    let _ = paid_log(&mut service, refund[0].clone());

    // a log of the enrollment was not paid, so it gives no token
    let free =
        log_of(ok(&mut service, create_log(Some(ENROLLMENT), None)));
    denied(
        &mut service,
        delete_log(&free, free.manage.clone(), blinds(1).0[0].clone()),
        Code::Invalid,
    );
    let _ = ok(&mut service, fetch(&free));
}

#[test]
fn an_exchange_keeps_the_count() {
    let (_dir, mut service) = service();
    let (_, tokens) = register(&mut service, 4);
    let old = tokens[0].key;
    at(START + PERIOD + 20);
    let exchange = |tokens: &[AccessToken], count| Operation::Exchange {
        kind: TokenKind::Chat,
        tokens: tokens.to_vec(),
        blinded: blinds(count).0,
    };
    denied(&mut service, exchange(&tokens[..3], 2), Code::Invalid);
    denied(&mut service, exchange(&[], 0), Code::Invalid);
    let (blinded, states) = blinds(3);
    let reply = ok(
        &mut service,
        Operation::Exchange {
            kind: TokenKind::Chat,
            tokens: tokens[..3].to_vec(),
            blinded,
        },
    );
    let fresh = issued(&mut service, reply, states);
    assert_eq!(fresh.len(), 3);
    assert!(fresh.iter().all(|token| token.key != old));
    denied(&mut service, exchange(&tokens[..1], 1), Code::Conflict);
    at(START + 2 * PERIOD + 50);
    denied(&mut service, exchange(&tokens[3..], 1), Code::Expired);
    for token in fresh {
        let _ = paid_log(&mut service, token);
    }
}

#[test]
fn the_enrollment_path_still_works() {
    let (_dir, mut service) = service();
    let log = log_of(ok(&mut service, create_log(Some(ENROLLMENT), None)));
    let reply = ok(&mut service, join_box(Some(ENROLLMENT), None, &log));
    assert!(matches!(reply, Reply::JoinBox { .. }));
    denied(
        &mut service,
        create_log(Some(Fixed([9; 32])), None),
        Code::Unauthorized,
    );
    denied(
        &mut service,
        join_box(Some(Fixed([9; 32])), None, &log),
        Code::Unauthorized,
    );
    // the frame of the enrollment path has no token field
    let json =
        serde_json::to_value(create_log(Some(ENROLLMENT), None)).unwrap();
    assert!(json.get("token").is_none());
    let back: Operation = serde_json::from_value(json).unwrap();
    assert!(matches!(
        back,
        Operation::CreateLog { enrollment: Some(_), token: None, .. }
    ));
}
