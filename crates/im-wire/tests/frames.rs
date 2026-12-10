use anyhow::Result;
use im_wire::*;
use std::io::{Cursor, Read};

fn request() -> Request {
    Request {
        version: PROTOCOL_VERSION,
        request_id: 7,
        operation: Operation::Fetch {
            log: Fixed([1; 32]),
            read: Fixed([2; 32]),
            after: 3,
            limit: 4,
        },
    }
}

#[test]
fn a_framed_request_roundtrip_preserves_id_and_operation() -> Result<()> {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &request())?;
    let declared = u32::from_be_bytes(bytes[..4].try_into()?);
    assert_eq!(declared as usize, bytes.len() - 4);
    let decoded: Request = read_frame(&mut Cursor::new(bytes))?;
    assert_eq!(decoded.request_id, 7);
    assert!(matches!(decoded.operation, Operation::Fetch { .. }));
    Ok(())
}

struct HeaderOnly(bool);

impl Read for HeaderOnly {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        assert!(!self.0, "oversized frame body must never be read");
        self.0 = true;
        buffer[..4].copy_from_slice(
            &(im_wire::MAX_FRAME as u32 + 1).to_be_bytes(),
        );
        Ok(4)
    }
}

#[test]
fn reject_oversized_frame_before_reading_its_body() {
    assert!(read_frame::<_, Request>(&mut HeaderOnly(false)).is_err());
}

fn parse_json(json: &[u8]) -> Result<Request> {
    let mut bytes = (json.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(json);
    read_frame(&mut Cursor::new(bytes))
}

#[test]
fn strict_request_schema_rejects_duplicate_and_unknown_fields(
) -> Result<()> {
    let valid = serde_json::to_vec(&request())?;
    assert!(parse_json(&valid).is_ok());
    let mut duplicate = b"{\"version\":3,".to_vec();
    duplicate.extend_from_slice(&valid[1..]);
    assert!(parse_json(&duplicate).is_err());
    let mut unknown = b"{\"unexpected\":0,".to_vec();
    unknown.extend_from_slice(&valid[1..]);
    assert!(parse_json(&unknown).is_err());
    Ok(())
}

#[test]
fn fixed_credentials_reject_wrong_size_and_noncanonical_base64() {
    let valid = "\"AAAAAAAAAAAAAAAAAAAAAA\"";
    assert!(serde_json::from_str::<Fixed<16>>(valid).is_ok());
    let padded = "\"AAAAAAAAAAAAAAAAAAAAAA==\"";
    assert!(serde_json::from_str::<Fixed<16>>(padded).is_err());
    assert!(serde_json::from_str::<Fixed<32>>(valid).is_err());
}

#[test]
fn ciphertext_limits_apply_before_allocating_decoded_data() {
    assert!(Blob::new(vec![0; MAX_ENVELOPE]).is_ok());
    assert!(Blob::new(vec![0; MAX_ENVELOPE + 1]).is_err());
    let excessive = format!("\"{}\"", "A".repeat(174765));
    assert!(serde_json::from_str::<Blob>(&excessive).is_err());
}

#[test]
fn private_credentials_are_redacted_from_debug_output() {
    let debug = format!("{:?}", request());
    assert!(!debug.contains(&Fixed([2; 32]).encode()));
}

fn token(byte: u8) -> Token {
    Fixed([byte; 32])
}

fn operations() -> Vec<Operation> {
    let blob = || Blob::new(vec![9; 40]).unwrap();
    vec![
        Operation::CheckEnrollment { enrollment: token(1) },
        Operation::CreateLog {
            enrollment: Some(token(1)),
            token: None,
            read_hash: token(2),
            write_hash: token(3),
            manage_hash: token(4),
            kind: None,
        },
        Operation::Append {
            log: token(5),
            write: token(6),
            record: blob(),
            record_hash: Some(token(7)),
        },
        Operation::DeleteRecord { log: token(5), seq: 3, token: token(9) },
        Operation::RotateTokens {
            log: token(5),
            manage: token(8),
            read_hash: token(2),
            write_hash: token(3),
            manage_hash: token(4),
        },
        Operation::Fetch {
            log: token(5),
            read: token(7),
            after: 1,
            limit: 2,
        },
        Operation::CreateJoinBox {
            enrollment: Some(token(1)),
            token: None,
            log: token(5),
            manage: token(8),
        },
        Operation::PostJoin {
            join_box: token(9),
            write: token(10),
            request: blob(),
            answer_hash: token(11),
        },
        Operation::Answer {
            log: token(5),
            manage: token(8),
            join_box: token(9),
            number: 1,
            answer: blob(),
        },
        Operation::FetchAnswer {
            join_box: token(9),
            number: 1,
            read: token(12),
        },
        Operation::FetchJoins {
            log: token(5),
            manage: token(8),
            join_box: token(9),
            after: 0,
        },
        Operation::CloseJoinBox {
            log: token(5),
            manage: token(8),
            join_box: token(9),
        },
        Operation::CreateLog {
            enrollment: None,
            token: Some(paid()),
            read_hash: token(2),
            write_hash: token(3),
            manage_hash: token(4),
            kind: None,
        },
        Operation::TokenKeys {},
        Operation::Redeem {
            right: token(1),
            secret: token(2),
            blinded: vec![blinded()],
        },
        Operation::Issue {
            secret: token(2),
            kind: TokenKind::Invite,
            blinded: vec![blinded(), blinded()],
        },
        Operation::Exchange {
            kind: TokenKind::Chat,
            tokens: vec![paid()],
            blinded: vec![blinded()],
        },
        Operation::DeleteLog {
            log: token(5),
            manage: token(8),
            blinded: blinded(),
        },
    ]
}

fn blinded() -> Blinded {
    Blinded::from_bytes(&[3; 32]).unwrap()
}

fn paid() -> AccessToken {
    AccessToken {
        key: KeyId([6; 32]),
        token: im_token::Token { input: [1; 32], output: [2; 64] },
    }
}

#[test]
fn each_operation_round_trips_exactly() -> Result<()> {
    for operation in operations() {
        let kind = operation.kind();
        let request = Request {
            version: PROTOCOL_VERSION,
            request_id: 1,
            operation,
        };
        let text = serde_json::to_vec(&request)?;
        let decoded: Request = serde_json::from_slice(&text)?;
        assert_eq!(decoded.operation.kind(), kind);
        assert_eq!(serde_json::to_vec(&decoded)?, text);
    }
    Ok(())
}

#[test]
fn version_three_is_required() -> Result<()> {
    let mut request = serde_json::to_value(request())?;
    assert!(serde_json::from_value::<Request>(request.clone()).is_ok());
    request["version"] = 2.into();
    assert!(serde_json::from_value::<Request>(request).is_err());
    Ok(())
}

#[test]
fn unknown_fields_and_old_operations_are_rejected() -> Result<()> {
    let mut request = serde_json::to_value(request())?;
    request["operation"]["extra"] = 1.into();
    assert!(serde_json::from_value::<Request>(request.clone()).is_err());
    request["operation"] = serde_json::json!({"op": "put"});
    assert!(serde_json::from_value::<Request>(request).is_err());
    Ok(())
}

#[test]
fn each_reply_round_trips() -> Result<()> {
    let public =
        im_token::IssuerKey::generate(&mut rand::rngs::OsRng).public();
    let evaluated = Evaluated::from_bytes(&[4; 32])?;
    let proof = Proof::from_bytes(&[5; 64])?;
    let replies = vec![
        Reply::Done,
        Reply::Log { log: token(1) },
        Reply::Appended { seq: 4 },
        Reply::Records {
            records: vec![Record {
                seq: 1,
                stored_at: 2,
                payload: Some(Blob::new(vec![1, 2])?),
                digest: token(4),
            }],
            oldest: 1,
        },
        Reply::JoinBox { join_box: token(2), write: token(3) },
        Reply::Posted { number: 5 },
        Reply::Joins {
            requests: vec![JoinEntry {
                number: 1,
                request: Blob::new(vec![3])?,
            }],
        },
        Reply::TokenKeys {
            list: SignedKeyList {
                counter: 3,
                keys: vec![ListedKey {
                    kind: TokenKind::Chat,
                    id: public.id(),
                    starts_at: 1,
                    ends_at: 2,
                    suite: "ristretto255-SHA512".into(),
                }],
                certificate: Blob::new(vec![4; 300])?,
                signature: Blob::new(vec![5; 72])?,
            },
            publics: vec![public.clone()],
            batch: 50,
        },
        Reply::Registered {
            evaluated: vec![evaluated.clone()],
            proof: proof.clone(),
            key: public.id(),
        },
        Reply::Issued {
            evaluated: vec![evaluated.clone()],
            proof: proof.clone(),
            key: public.id(),
        },
        Reply::Refunded { evaluated, proof, key: public.id() },
    ];
    for reply in replies {
        let response = Response {
            version: PROTOCOL_VERSION,
            request_id: 1,
            outcome: Outcome::Ok(reply),
        };
        let text = serde_json::to_vec(&response)?;
        let decoded: Response = serde_json::from_slice(&text)?;
        assert_eq!(serde_json::to_vec(&decoded)?, text);
    }
    Ok(())
}
