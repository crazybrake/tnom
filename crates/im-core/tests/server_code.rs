use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_core::client::ConnectionInfo;
use im_core::server_code::{is_server_code, ServerCode, ServerCodeError};
use im_wire::Fixed;
use sha2::{Digest, Sha256};

fn sample(endpoint: &str) -> ServerCode {
    ServerCode {
        connection: ConnectionInfo {
            endpoint: endpoint.to_owned(),
            pin: Fixed([7; 32]),
        },
        enrollment: Fixed([9; 32]),
    }
}

fn raw(version: u8, endpoint: &[u8]) -> String {
    raw_with(version, endpoint, 0)
}

fn raw_with(version: u8, endpoint: &[u8], extra: usize) -> String {
    let mut bytes = vec![version];
    bytes.extend_from_slice(&(endpoint.len() as u16).to_be_bytes());
    bytes.extend_from_slice(endpoint);
    bytes.extend_from_slice(&[1; 64]);
    bytes.extend(std::iter::repeat(5).take(extra));
    let sum = Sha256::digest(&bytes);
    bytes.extend_from_slice(&sum[..4]);
    format!("ims1:{}", URL_SAFE_NO_PAD.encode(bytes))
}

#[test]
fn a_code_round_trips() {
    let code = sample("chat.example:7443");
    let text = code.encode();
    assert!(text.starts_with("ims1:"));
    let back = ServerCode::decode(&text).unwrap();
    assert_eq!(back.connection.endpoint, "chat.example:7443");
    assert_eq!(back.connection.pin.encode(), code.connection.pin.encode());
    assert_eq!(back.enrollment.encode(), code.enrollment.encode());
}

#[test]
fn a_code_with_line_breaks_and_box_characters_decodes() {
    let text = sample("chat.example:7443").encode();
    let (a, b) = text.split_at(text.len() / 2);
    let framed = format!("│ {a}\n│ {b} │");
    assert!(is_server_code(&framed));
    let back = ServerCode::decode(&framed).unwrap();
    assert_eq!(back.connection.endpoint, "chat.example:7443");
}

#[test]
fn a_changed_character_is_a_checksum_error() {
    let mut text = sample("chat.example:7443").encode().to_string();
    let i = text.len() - 10;
    let old = text.as_bytes()[i];
    let new = if old == b'A' { 'B' } else { 'A' };
    text.replace_range(i..i + 1, &new.to_string());
    assert_eq!(
        ServerCode::decode(&text).err(),
        Some(ServerCodeError::Checksum)
    );
}

#[test]
fn a_short_code_is_damaged() {
    assert_eq!(
        ServerCode::decode("ims1:AAA").err(),
        Some(ServerCodeError::Damaged)
    );
}

#[test]
fn version_2_needs_a_newer_client() {
    assert_eq!(
        ServerCode::decode(&raw(2, b"a:1")).err(),
        Some(ServerCodeError::Version(2))
    );
}

#[test]
fn an_endpoint_of_1025_bytes_is_damaged() {
    assert_eq!(
        ServerCode::decode(&raw(1, &[b'a'; 1025])).err(),
        Some(ServerCodeError::Damaged)
    );
    assert!(ServerCode::decode(&raw(1, &[b'a'; 1024])).is_ok());
}

#[test]
fn an_invitation_is_not_a_server_code() {
    assert_eq!(
        ServerCode::decode("im1:abc").err(),
        Some(ServerCodeError::NotACode)
    );
    assert!(!is_server_code("im1:abc"));
}

#[test]
fn extra_bytes_before_the_checksum_are_damaged() {
    assert_eq!(
        ServerCode::decode(&raw_with(1, b"a:1", 1)).err(),
        Some(ServerCodeError::Damaged)
    );
}
