use im_core::vault::Vault;
use im_server::{
    access::AccessSettings,
    stats::{DayRow, STATS_FILE},
    QueueService,
};
use im_token::{blind, finalize_batch, BlindState};
use im_wire::{
    AccessToken, Blinded, Blob, Code, Evaluated, Fixed, Hash, KeyId,
    LogId, Operation, Outcome, Proof, PublicKey, Reply, Request, Token,
    TokenKind, PROTOCOL_VERSION,
};
use im_wire::{KeyListError, SignedKeyList};
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::io;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tracing_subscriber::fmt::MakeWriter;
use zeroize::Zeroizing;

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
    service_with(AccessSettings {
        key_period: PERIOD,
        ..Default::default()
    })
}

fn service_with(settings: AccessSettings) -> (TempDir, QueueService) {
    let (dir, mut service) = bare(settings);
    let (certificate, private_key) = identity();
    service.set_identity(certificate, private_key).unwrap();
    (dir, service)
}

// A service with no TLS identity.
fn bare(settings: AccessSettings) -> (TempDir, QueueService) {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    let mut service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    service.set_clock(clock);
    service.set_access_settings(settings);
    (dir, service)
}

// A TLS identity as `tnomd` makes it: the certificate and its key.
fn identity() -> (Vec<u8>, Zeroizing<Vec<u8>>) {
    let made =
        rcgen::generate_simple_self_signed(vec!["localhost".into()])
            .unwrap();
    let key = Zeroizing::new(made.signing_key.serialize_der());
    (made.cert.der().to_vec(), key)
}

fn pin_of(certificate: &[u8]) -> Token {
    Fixed(Sha256::digest(certificate).into())
}

fn listed(service: &mut QueueService) -> (SignedKeyList, Vec<PublicKey>) {
    let Reply::TokenKeys { list, publics, .. } =
        ok(service, Operation::TokenKeys {})
    else {
        panic!("expected token keys")
    };
    (list, publics)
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
    let (list, publics) = listed(service);
    let at = list.keys.iter().position(|key| key.id == *id).unwrap();
    let public = publics[at].clone();
    assert_eq!(public.id(), *id, "the ID is the hash of the key");
    public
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
        kind: None,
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
    let keys = listed(&mut service).0.keys;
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
        answer_hash: Fixed([7; 32]),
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
    // an exchange counts apart: it is not a spend
    let row = today(&mut service);
    assert_eq!((row.exchanged, row.spent_chat), (3, 0));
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

// 31 bytes of 0xff and 0xfc are not the encoding of a group element.
fn off_curve() -> Blinded {
    let text = format!("{}w", "_".repeat(42));
    serde_json::from_value(serde_json::Value::String(text)).unwrap()
}

const DAY: u64 = 24 * 60 * 60;

fn issue_op(secret: &Token, kind: TokenKind, count: usize) -> Operation {
    Operation::Issue {
        secret: secret.clone(),
        kind,
        blinded: blinds(count).0,
    }
}

// A registration from `right` with one chat token.
fn redeem_with(
    service: &mut QueueService,
    right: &Token,
) -> (Token, Outcome) {
    let secret = Fixed(rand::random());
    let outcome = call(
        service,
        Operation::Redeem {
            right: right.clone(),
            secret: secret.clone(),
            blinded: blinds(1).0,
        },
    );
    (secret, outcome)
}

// The refusals of budgets, counted in all days.
fn refusals(dir: &TempDir, service: QueueService) -> i64 {
    drop(service);
    let mut vault =
        Vault::open(&dir.path().join("profile"), PASSWORD).unwrap();
    vault
        .transaction(|conn| {
            Ok(conn.query_row(
                "SELECT COALESCE(SUM(quota_refusals), 0) FROM daily",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap()
}

#[test]
fn a_budget_bounds_the_issue() {
    let (dir, mut service) = service_with(AccessSettings {
        chat_budget: 60,
        ..Default::default()
    });
    // the batch of the redeem counts; a token over the batch size,
    // the self group token, does not
    let right = service.add_voucher().unwrap();
    let secret: Token = Fixed([7; 32]);
    let redeem = Operation::Redeem {
        right,
        secret: secret.clone(),
        blinded: blinds(51).0,
    };
    let _ = ok(&mut service, redeem);
    // 50 + 10 reach the budget; one more passes it
    let _ = ok(&mut service, issue_op(&secret, TokenKind::Chat, 10));
    denied(
        &mut service,
        issue_op(&secret, TokenKind::Chat, 1),
        Code::Quota,
    );
    // invitations have their own budget
    let _ = ok(&mut service, issue_op(&secret, TokenKind::Invite, 1));

    // a refund and an exchange are outside the count
    let (_, tokens) = register(&mut service, 3);
    let log = paid_log(&mut service, tokens[0].clone());
    let (blinded, states) = blinds(1);
    let reply = ok(
        &mut service,
        delete_log(&log, log.manage.clone(), blinded[0].clone()),
    );
    let Reply::Refunded { evaluated, proof, key } = reply else {
        panic!("expected a refund")
    };
    let _ = unblind(&mut service, states, &[evaluated], &proof, key);
    denied(
        &mut service,
        issue_op(&secret, TokenKind::Chat, 1),
        Code::Quota,
    );
    let exchange = Operation::Exchange {
        kind: TokenKind::Chat,
        tokens: tokens[1..].to_vec(),
        blinded: blinds(2).0,
    };
    let _ = ok(&mut service, exchange);

    // the invitation budget: 3 at the start
    let _ = ok(&mut service, issue_op(&secret, TokenKind::Invite, 1));
    denied(
        &mut service,
        issue_op(&secret, TokenKind::Invite, 2),
        Code::Quota,
    );
    let _ = ok(&mut service, issue_op(&secret, TokenKind::Invite, 1));
    denied(
        &mut service,
        issue_op(&secret, TokenKind::Invite, 1),
        Code::Quota,
    );
    assert_eq!(refusals(&dir, service), 4);
}

#[test]
fn an_invited_registration_waits_before_inviting() {
    let (_dir, mut service) = service_with(AccessSettings::default());
    let right = service.add_invite().unwrap();
    let (secret, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Ok(_)));
    let invite = |count| issue_op(&secret, TokenKind::Invite, count);
    denied(&mut service, invite(1), Code::Quota);
    // chat tokens come at once
    let _ = ok(&mut service, issue_op(&secret, TokenKind::Chat, 1));
    at(START + 7 * DAY - 1);
    denied(&mut service, invite(1), Code::Quota);
    at(START + 7 * DAY);
    let _ = ok(&mut service, invite(3));
    denied(&mut service, invite(1), Code::Quota);
}

#[test]
fn a_voucher_registration_invites_at_once() {
    let (_dir, mut service) = service_with(AccessSettings::default());
    let right = service.add_voucher().unwrap();
    let (secret, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Ok(_)));
    let _ = ok(&mut service, issue_op(&secret, TokenKind::Invite, 3));
    denied(
        &mut service,
        issue_op(&secret, TokenKind::Invite, 1),
        Code::Quota,
    );
}

#[test]
fn the_invite_balance_refills_to_its_maximum() {
    let (_dir, mut service) = service_with(AccessSettings::default());
    let right = service.add_voucher().unwrap();
    let (secret, _) = redeem_with(&mut service, &right);
    let invite = |count| issue_op(&secret, TokenKind::Invite, count);
    let _ = ok(&mut service, invite(3));
    at(START + 7 * DAY - 1);
    denied(&mut service, invite(1), Code::Quota);
    at(START + 7 * DAY);
    let _ = ok(&mut service, invite(1));
    denied(&mut service, invite(1), Code::Quota);
    // two periods and a half give two
    at(START + 7 * DAY + 17 * DAY);
    denied(&mut service, invite(3), Code::Quota);
    let _ = ok(&mut service, invite(2));
    denied(&mut service, invite(1), Code::Quota);
    // a long time gives the maximum and no more
    at(START + 400 * DAY);
    denied(&mut service, invite(21), Code::Quota);
    let _ = ok(&mut service, invite(20));
    denied(&mut service, invite(1), Code::Quota);
}

// `count` invite tokens of a registration.
fn invite_tokens(
    service: &mut QueueService,
    secret: &Token,
    count: usize,
) -> Vec<AccessToken> {
    let (blinded, states) = blinds(count);
    let reply = ok(
        service,
        Operation::Issue {
            secret: secret.clone(),
            kind: TokenKind::Invite,
            blinded,
        },
    );
    issued(service, reply, states)
}

fn make_right(
    token: &AccessToken,
    right: &Token,
    expires_at: u64,
) -> Operation {
    Operation::MakeRight {
        token: token.clone(),
        right_hash: hash(right),
        expires_at,
    }
}

fn balance_of(service: &mut QueueService, secret: &Token) -> (u32, u64) {
    let Reply::Balance { invite, next_at } =
        ok(service, Operation::Balance { secret: secret.clone() })
    else {
        panic!("expected a balance")
    };
    (invite, next_at)
}

#[test]
fn an_invite_token_makes_a_right_once() {
    let (_dir, mut service) = service();
    let (secret, _) = register(&mut service, 1);
    let tokens = invite_tokens(&mut service, &secret, 2);
    let right: Token = Fixed(rand::random());
    let end = START + DAY;
    assert!(matches!(
        ok(&mut service, make_right(&tokens[0], &right, end)),
        Reply::Done
    ));
    // the token is spent
    let other: Token = Fixed(rand::random());
    denied(
        &mut service,
        make_right(&tokens[0], &other, end),
        Code::Conflict,
    );
    // a known hash is a conflict, and the second token stays good
    denied(
        &mut service,
        make_right(&tokens[1], &right, end),
        Code::Conflict,
    );
    assert!(matches!(
        ok(&mut service, make_right(&tokens[1], &other, end)),
        Reply::Done
    ));
    // a chat token does not make a right
    let (_, chat) = register(&mut service, 1);
    denied(
        &mut service,
        make_right(&chat[0], &Fixed(rand::random()), end),
        Code::Unauthorized,
    );
    // the right registers once
    let (_, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Ok(_)));
    let (_, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Error(Code::Conflict)));
}

#[test]
fn a_right_of_an_invite_registers_with_the_delay() {
    let (_dir, mut service) = service();
    let (secret, _) = register(&mut service, 1);
    let tokens = invite_tokens(&mut service, &secret, 1);
    let right: Token = Fixed(rand::random());
    let _ = ok(&mut service, make_right(&tokens[0], &right, START + DAY));
    let (invited, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Ok(_)));
    denied(
        &mut service,
        issue_op(&invited, TokenKind::Invite, 1),
        Code::Quota,
    );
    let _ = ok(&mut service, issue_op(&invited, TokenKind::Chat, 1));
    at(START + 7 * DAY);
    let _ = ok(&mut service, issue_op(&invited, TokenKind::Invite, 1));
}

#[test]
fn an_expired_right_is_refused_and_deleted() {
    let (dir, mut service) = service();
    let (secret, _) = register(&mut service, 1);
    let tokens = invite_tokens(&mut service, &secret, 2);
    let (first, second): (Token, Token) =
        (Fixed(rand::random()), Fixed(rand::random()));
    let _ = ok(&mut service, make_right(&tokens[0], &first, START + 100));
    let _ = ok(&mut service, make_right(&tokens[1], &second, START + 100));
    // used in time, a right stays after its end
    let (_, outcome) = redeem_with(&mut service, &second);
    assert!(matches!(outcome, Outcome::Ok(_)));
    at(START + 99);
    let rights = |service: &mut QueueService| {
        // a log with the enrollment runs the cleanup pass
        let _ = call(service, create_log(Some(ENROLLMENT), None));
    };
    rights(&mut service);
    at(START + 100);
    let (_, outcome) = redeem_with(&mut service, &first);
    assert!(matches!(outcome, Outcome::Error(Code::Expired)));
    rights(&mut service);
    drop(service);
    let mut vault =
        Vault::open(&dir.path().join("profile"), PASSWORD).unwrap();
    let left: i64 = vault
        .transaction(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM rights WHERE hash = ?1",
                [hash(&first).0.as_slice()],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(left, 0, "the unspent right is deleted");
    let kept: i64 = vault
        .transaction(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM rights WHERE hash = ?1",
                [hash(&second).0.as_slice()],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(kept, 1, "the spent right stays");
}

#[test]
fn a_right_over_thirty_days_is_invalid() {
    let (_dir, mut service) = service();
    let (secret, _) = register(&mut service, 1);
    let tokens = invite_tokens(&mut service, &secret, 1);
    let right: Token = Fixed(rand::random());
    for end in [START + 30 * DAY + 1, START, START - 1] {
        denied(
            &mut service,
            make_right(&tokens[0], &right, end),
            Code::Invalid,
        );
    }
    // the refusals spent nothing; 30 days is the limit
    assert!(matches!(
        ok(&mut service, make_right(&tokens[0], &right, START + 30 * DAY)),
        Reply::Done
    ));
}

#[test]
fn balance_shows_the_refill_and_the_delay() {
    let (_dir, mut service) = service_with(AccessSettings::default());
    let (secret, _) = register(&mut service, 1);
    assert_eq!(balance_of(&mut service, &secret), (3, START + 7 * DAY));
    let _ = invite_tokens(&mut service, &secret, 2);
    assert_eq!(balance_of(&mut service, &secret), (1, START + 7 * DAY));
    at(START + 7 * DAY);
    assert_eq!(balance_of(&mut service, &secret), (2, START + 14 * DAY));
    at(START + 400 * DAY);
    assert_eq!(balance_of(&mut service, &secret), (20, 0));
    // an invited registration
    let right = service.add_invite().unwrap();
    let (invited, _) = redeem_with(&mut service, &right);
    let end = START + 407 * DAY;
    assert_eq!(balance_of(&mut service, &invited), (0, end));
    at(end);
    assert_eq!(balance_of(&mut service, &invited), (3, end + 7 * DAY));
    denied(
        &mut service,
        Operation::Balance { secret: Fixed([9; 32]) },
        Code::Unauthorized,
    );
}

fn invite_state_of(
    service: &mut QueueService,
    secret: &Token,
) -> (u32, u64, bool) {
    let Reply::InviteState { invite, next_at, delayed } =
        ok(service, Operation::InviteState { secret: secret.clone() })
    else {
        panic!("expected an invite state")
    };
    (invite, next_at, delayed)
}

#[test]
fn invite_state_tells_the_delay_of_a_right_registration() {
    let (_dir, mut service) = service_with(AccessSettings::default());
    let (secret, _) = register(&mut service, 1);
    assert_eq!(
        invite_state_of(&mut service, &secret),
        (3, START + 7 * DAY, false)
    );
    // a spent budget is no delay
    let _ = invite_tokens(&mut service, &secret, 3);
    assert_eq!(
        invite_state_of(&mut service, &secret),
        (0, START + 7 * DAY, false)
    );
    let right = service.add_invite().unwrap();
    let (invited, _) = redeem_with(&mut service, &right);
    let end = START + 7 * DAY;
    assert_eq!(invite_state_of(&mut service, &invited), (0, end, true));
    assert_eq!(balance_of(&mut service, &invited), (0, end));
    at(end);
    assert_eq!(
        invite_state_of(&mut service, &invited),
        (3, end + 7 * DAY, false)
    );
    denied(
        &mut service,
        Operation::InviteState { secret: Fixed([9; 32]) },
        Code::Unauthorized,
    );
}

#[test]
fn balance_changes_nothing() {
    let (dir, mut service) = service_with(AccessSettings::default());
    let (secret, _) = register(&mut service, 1);
    at(START + 20 * DAY);
    let first = balance_of(&mut service, &secret);
    assert_eq!(balance_of(&mut service, &secret), first);
    drop(service);
    let mut vault =
        Vault::open(&dir.path().join("profile"), PASSWORD).unwrap();
    let row: (u32, i64) = vault
        .transaction(|conn| {
            Ok(conn.query_row(
                "SELECT invite_balance, invite_refill_at
                 FROM registrations WHERE hash = ?1",
                [hash(&secret).0.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .unwrap();
    assert_eq!(row, (3, START as i64));
}

#[test]
fn the_daily_ceiling_refuses_and_resets() {
    let (dir, mut service) = service_with(AccessSettings {
        daily_registrations: 2,
        ..Default::default()
    });
    for _ in 0..2 {
        let right = service.add_voucher().unwrap();
        let (_, outcome) = redeem_with(&mut service, &right);
        assert!(matches!(outcome, Outcome::Ok(_)));
    }
    let right = service.add_voucher().unwrap();
    let (_, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Error(Code::Quota)));
    // the refused redeem did not count a registration
    assert_eq!(today(&mut service).registrations, 2);
    // the refusal did not spend the right
    at(START + DAY);
    let (_, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Ok(_)));
    let right = service.add_voucher().unwrap();
    let (_, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Ok(_)));
    let right = service.add_voucher().unwrap();
    let (_, outcome) = redeem_with(&mut service, &right);
    assert!(matches!(outcome, Outcome::Error(Code::Quota)));
    assert_eq!(refusals(&dir, service), 2);
}

#[test]
fn a_join_box_with_a_token_needs_a_free_log() {
    let (_dir, mut service) = service();
    let (_, tokens) = register(&mut service, 2);
    let log = paid_log(&mut service, tokens[0].clone());
    // the log is paid already: refused before the token is spent
    denied(
        &mut service,
        join_box(None, Some(tokens[1].clone()), &log),
        Code::Invalid,
    );
    let _ = paid_log(&mut service, tokens[1].clone());
}

#[test]
fn an_invalid_element_rolls_back_a_redeem() {
    let (_dir, mut service) = service();
    let right = service.add_voucher().unwrap();
    let secret: Token = Fixed([7; 32]);
    let bad = Operation::Redeem {
        right: right.clone(),
        secret: secret.clone(),
        blinded: vec![off_curve()],
    };
    denied(&mut service, bad, Code::Invalid);
    let (blinded, _) = blinds(1);
    let again = Operation::Redeem { right, secret, blinded };
    let _ = ok(&mut service, again);
}

#[test]
fn an_invalid_element_rolls_back_a_delete() {
    let (_dir, mut service) = service();
    let (_, tokens) = register(&mut service, 1);
    let log = paid_log(&mut service, tokens[0].clone());
    let bad = delete_log(&log, log.manage.clone(), off_curve());
    denied(&mut service, bad, Code::Invalid);
    let _ = ok(&mut service, fetch(&log));
}

// The row of statistics for the day of the clock.
fn today(service: &mut QueueService) -> DayRow {
    let stats = service.stats().unwrap();
    stats.daily.into_iter().last().unwrap()
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Sink {
    type Writer = Sink;

    fn make_writer(&self) -> Sink {
        self.clone()
    }
}

// The log text that `run` writes.
fn logged(run: impl FnOnce()) -> String {
    let sink = Sink::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(sink.clone())
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let bytes = sink.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

fn fill_a_day(service: &mut QueueService) {
    let right = service.add_voucher().unwrap();
    let (_, outcome) = redeem_with(service, &right);
    assert!(matches!(outcome, Outcome::Ok(_)));
}

#[test]
fn a_full_ceiling_logs_a_warning() {
    let (dir, mut service) = service_with(AccessSettings {
        daily_registrations: 2,
        ..Default::default()
    });
    fill_a_day(&mut service);
    let text = logged(|| service.publish_stats(dir.path()).unwrap());
    assert!(!text.contains("ceiling"), "{text}");
    fill_a_day(&mut service);
    let text = logged(|| service.publish_stats(dir.path()).unwrap());
    assert!(text.contains("WARN"), "{text}");
    assert!(text.contains("daily registration ceiling"), "{text}");
    assert!(!text.contains("3 days"), "{text}");
    // one warning for each day, not one for each minute
    let text = logged(|| service.publish_stats(dir.path()).unwrap());
    assert!(!text.contains("ceiling"), "{text}");
}

#[test]
fn a_ceiling_on_three_days_in_a_row_logs_a_warning() {
    let (dir, mut service) = service_with(AccessSettings {
        daily_registrations: 1,
        ..Default::default()
    });
    for day in 0..3 {
        at(START + day * DAY);
        fill_a_day(&mut service);
        let text = logged(|| service.publish_stats(dir.path()).unwrap());
        assert_eq!(text.contains("3 days in a row"), day == 2, "{text}");
    }
}

#[test]
fn storage_over_90_percent_logs_a_warning() {
    let (dir, mut service) = service();
    service.set_total_limit(1000);
    let log = log_of(ok(&mut service, create_log(Some(ENROLLMENT), None)));
    let append = |service: &mut QueueService, size: usize| {
        ok(
            service,
            Operation::Append {
                log: log.id.clone(),
                write: log.write.clone(),
                record: Blob::new(vec![7; size]).unwrap(),
                record_hash: None,
            },
        )
    };
    append(&mut service, 800);
    let text = logged(|| service.publish_stats(dir.path()).unwrap());
    assert!(!text.contains("storage"), "{text}");
    append(&mut service, 150);
    let text = logged(|| service.publish_stats(dir.path()).unwrap());
    assert!(text.contains("storage is over 90 percent"), "{text}");
    let text = logged(|| service.publish_stats(dir.path()).unwrap());
    assert!(!text.contains("storage"), "{text}");
    let stats = service.stats().unwrap();
    assert_eq!((stats.live_logs, stats.stored_bytes), (1, 950));
    assert!(dir.path().join(STATS_FILE).exists());
}

#[test]
fn vouchers_are_made_in_one_step() {
    let (_dir, mut service) = service();
    let rights = service.add_vouchers(3).unwrap();
    assert_eq!(rights.len(), 3);
    for right in rights {
        let (_, outcome) = redeem_with(&mut service, &right);
        assert!(matches!(outcome, Outcome::Ok(_)));
        let (_, outcome) = redeem_with(&mut service, &right);
        assert!(matches!(outcome, Outcome::Error(Code::Conflict)));
    }
}

#[test]
fn a_rotation_holds_under_a_longer_period() {
    let (_dir, mut service) = service_with(AccessSettings::default());
    let (_, tokens) = register(&mut service, 1);
    let old = tokens[0].key;
    service.rotate_token_keys().unwrap();
    // a restart with a longer period must not reopen the keys
    service.set_access_settings(AccessSettings {
        key_period: 90 * DAY,
        ..Default::default()
    });
    denied(
        &mut service,
        create_log(None, Some(tokens[0].clone())),
        Code::Expired,
    );
    let keys = listed(&mut service).0.keys;
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().all(|key| key.id != old));
}

#[test]
fn a_rotation_ends_the_keys_and_the_old_tokens() {
    let (_dir, mut service) = service();
    let (secret, tokens) = register(&mut service, 2);
    let old = tokens[0].key;
    service.rotate_token_keys().unwrap();
    // an unspent token of the old key is out at once
    denied(
        &mut service,
        create_log(None, Some(tokens[0].clone())),
        Code::Expired,
    );
    // the listing has new keys of both kinds, not the old key
    let keys = listed(&mut service).0.keys;
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().all(|key| key.id != old));
    // a new issue works with a new key
    let (blinded, states) = blinds(1);
    let reply = ok(
        &mut service,
        Operation::Issue { secret, kind: TokenKind::Chat, blinded },
    );
    let fresh = issued(&mut service, reply, states);
    assert_ne!(fresh[0].key, old);
    let _ = paid_log(&mut service, fresh[0].clone());
}

#[test]
fn token_keys_come_in_a_signed_list() {
    let (_dir, mut service) = bare(AccessSettings {
        key_period: PERIOD,
        batch_size: 7,
        ..Default::default()
    });
    let (certificate, private_key) = identity();
    let pin = pin_of(&certificate);
    service.set_identity(certificate, private_key).unwrap();
    let Reply::TokenKeys { list, publics, batch } =
        ok(&mut service, Operation::TokenKeys {})
    else {
        panic!("expected token keys")
    };
    assert_eq!(list.verify(&pin), Ok(()));
    assert_eq!(list.counter, 1);
    assert_eq!(list.keys.len(), 2);
    assert_eq!(publics.len(), list.keys.len());
    for (key, public) in list.keys.iter().zip(&publics) {
        assert_eq!(public.id(), key.id);
    }
    assert_eq!(batch, 7);
    // the list of another gateway does not pass under this pin
    assert_eq!(list.verify(&pin_of(b"other")), Err(KeyListError::Pin));
}

#[test]
fn the_counter_stays_while_the_keys_stay() {
    let (dir, mut service) = service();
    let (certificate, private_key) = identity();
    service
        .set_identity(certificate.clone(), private_key.clone())
        .unwrap();
    let (first, _) = listed(&mut service);
    at(START + PERIOD / 2);
    let (second, _) = listed(&mut service);
    assert_eq!(first, second);
    // a restart keeps the stored list
    drop(service);
    let vault =
        Vault::open(&dir.path().join("profile"), PASSWORD).unwrap();
    let mut service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    service.set_clock(clock);
    service.set_access_settings(AccessSettings {
        key_period: PERIOD,
        ..Default::default()
    });
    service.set_identity(certificate, private_key).unwrap();
    let (third, _) = listed(&mut service);
    assert_eq!(first, third);
}

#[test]
fn a_turnover_and_a_rotation_raise_the_counter() {
    let (_dir, mut service) = service();
    let (first, _) = listed(&mut service);
    // the next period: a new key of each kind, the old keys stay
    at(START + PERIOD);
    let (turned, _) = listed(&mut service);
    assert_eq!(turned.counter, first.counter + 1);
    assert_eq!(turned.keys.len(), 4);
    assert!(!turned.same_keys(&first));
    service.rotate_token_keys().unwrap();
    let (rotated, _) = listed(&mut service);
    assert_eq!(rotated.counter, turned.counter + 1);
    assert_eq!(rotated.keys.len(), 2);
    // the next turnover adds a key, and then the old key leaves
    at(START + 2 * PERIOD + PERIOD / 2);
    let (later, _) = listed(&mut service);
    assert_eq!(later.counter, rotated.counter + 1);
    assert_eq!(later.keys.len(), 4);
    at(START + 3 * PERIOD);
    let (left, _) = listed(&mut service);
    assert_eq!(left.counter, later.counter + 1);
    assert_eq!(left.keys.len(), 2);
}

#[test]
fn token_keys_need_an_identity() {
    let (_dir, mut service) = bare(AccessSettings::default());
    denied(&mut service, Operation::TokenKeys {}, Code::Unavailable);
    // a key that is not the key of the certificate is refused
    let (certificate, _) = identity();
    let (_, other) = identity();
    assert!(service.set_identity(certificate, other).is_err());
    denied(&mut service, Operation::TokenKeys {}, Code::Unavailable);
}

#[test]
fn a_listed_key_names_its_suite() {
    let (_dir, mut service) =
        bare(AccessSettings { key_period: PERIOD, ..Default::default() });
    let (certificate, private_key) = identity();
    let pin = pin_of(&certificate);
    service.set_identity(certificate, private_key).unwrap();
    let (list, _) = listed(&mut service);
    assert!(!list.keys.is_empty());
    for key in &list.keys {
        assert_eq!(key.suite, "ristretto255-SHA512");
    }
    assert_eq!(list.verify(&pin), Ok(()));
}
