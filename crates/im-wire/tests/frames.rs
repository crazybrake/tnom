use anyhow::Result;
use im_wire::*;
use std::io::{Cursor, Read};

fn request() -> Request {
    Request {
        version: 1,
        request_id: 7,
        operation: Operation::Ack {
            queue: Fixed([1; 16]),
            read: Fixed([2; 32]),
            envelope_id: Fixed([3; 32]),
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
    assert!(matches!(decoded.operation, Operation::Ack { .. }));
    Ok(())
}

struct HeaderOnly(bool);

impl Read for HeaderOnly {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        assert!(!self.0, "oversized frame body must never be read");
        self.0 = true;
        buffer[..4].copy_from_slice(&262145u32.to_be_bytes());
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
    let mut duplicate = b"{\"version\":1,".to_vec();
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
