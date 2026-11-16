use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_core::group::contact::{
    open_request, seal_request, ContactCode, GroupAdmission, JoinRequest,
    UnsupportedCode, LIFETIME,
};
use im_core::group::{GroupKind, InviteKind};
use im_wire::Fixed;
use zeroize::Zeroizing;

const NOW: u64 = 1_800_000_000;

fn code() -> ContactCode {
    ContactCode {
        endpoint: "127.0.0.1:7443".into(),
        pin: Fixed([1; 32]),
        join_box: Fixed([2; 32]),
        write: Fixed([3; 32]),
        secret: Zeroizing::new([4; 32]),
        expires_at: NOW + LIFETIME,
        kind: GroupKind::Direct,
        title: None,
        admission: None,
    }
}

fn group_code() -> ContactCode {
    ContactCode {
        kind: GroupKind::Group,
        title: Some("Secret plans".into()),
        expires_at: NOW + 30 * LIFETIME,
        admission: Some(GroupAdmission {
            group_id: Fixed([9; 32]),
            kind: InviteKind::Link,
        }),
        ..code()
    }
}

fn raw(text: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(text.strip_prefix("im:").unwrap()).unwrap()
}

fn text(bytes: &[u8]) -> String {
    format!("im:{}", URL_SAFE_NO_PAD.encode(bytes))
}

fn request(size: usize) -> JoinRequest {
    JoinRequest { key_package: vec![7; size] }
}

#[test]
fn a_code_round_trips_and_is_canonical() {
    let text = code().encode().unwrap();
    assert!(text.starts_with("im:"));
    let decoded = ContactCode::decode(&text, NOW).unwrap();
    assert_eq!(decoded.endpoint, "127.0.0.1:7443");
    assert!(decoded.join_box == Fixed([2; 32]));
    assert_eq!(*decoded.secret, [4; 32]);
    assert_eq!(decoded.encode().unwrap().as_str(), text.as_str());
}

#[test]
fn changed_truncated_or_padded_codes_fail() {
    let text = code().encode().unwrap();
    let cut = &text[..text.len() - 3];
    let padded = format!("{}=", text.as_str());
    let longer = format!("{}A", text.as_str());
    let other = text.replacen("im:", "im1:", 1);
    for bad in [cut, padded.as_str(), longer.as_str(), other.as_str()] {
        assert!(ContactCode::decode(bad, NOW).is_err(), "{bad}");
    }
}

#[test]
fn an_expired_code_fails() {
    let text = code().encode().unwrap();
    assert!(ContactCode::decode(&text, NOW + LIFETIME).is_err());
    let mut far = code();
    far.expires_at = NOW + 2 * LIFETIME;
    let text = far.encode().unwrap();
    assert!(ContactCode::decode(&text, NOW).is_err());
}

#[test]
fn a_request_opens_only_with_its_secret() {
    let sealed = seal_request(&[4; 32], &request(100)).unwrap();
    let opened = open_request(&[4; 32], &sealed).unwrap();
    assert_eq!(opened.key_package.len(), 100);
    assert!(open_request(&[5; 32], &sealed).is_err());
    let mut changed = sealed.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    assert!(open_request(&[4; 32], &changed).is_err());
}

#[test]
fn a_request_above_8192_bytes_cannot_be_sealed() {
    assert!(seal_request(&[4; 32], &request(8192)).is_err());
}

#[test]
fn a_group_code_carries_its_title() {
    let encoded = group_code().encode().unwrap();
    let decoded = ContactCode::decode(&encoded, NOW).unwrap();
    assert_eq!(decoded.kind, GroupKind::Group);
    assert_eq!(decoded.title.as_deref(), Some("Secret plans"));
    assert_eq!(*decoded.secret, [4; 32]);
    let direct =
        ContactCode::decode(&code().encode().unwrap(), NOW).unwrap();
    assert_eq!(direct.kind, GroupKind::Direct);
    assert_eq!(direct.title, None);
}

#[test]
fn a_title_is_not_readable_in_the_code() {
    let encoded = group_code().encode().unwrap();
    let bytes = raw(&encoded);
    assert!(!bytes.windows(6).any(|window| window == b"Secret"));
    assert!(!encoded.contains(&URL_SAFE_NO_PAD.encode("Secret plans")));
}

#[test]
fn a_changed_title_ciphertext_fails() {
    let mut bytes = raw(&group_code().encode().unwrap());
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    assert!(ContactCode::decode(&text(&bytes), NOW).is_err());
}

#[test]
fn the_kind_must_match_the_title() {
    let mut bytes = raw(&code().encode().unwrap());
    bytes[8] = 1;
    assert!(ContactCode::decode(&text(&bytes), NOW).is_err());
    let mut bytes = raw(&group_code().encode().unwrap());
    bytes[8] = 0;
    assert!(ContactCode::decode(&text(&bytes), NOW).is_err());
    let mut bad = code();
    bad.title = Some("x".into());
    assert!(bad.encode().is_err());
    let mut bad = group_code();
    bad.title = None;
    assert!(bad.encode().is_err());
}

#[test]
fn a_group_link_may_live_30_days() {
    let encoded = group_code().encode().unwrap();
    assert!(ContactCode::decode(&encoded, NOW).is_ok());
    let mut far = group_code();
    far.expires_at = NOW + 31 * LIFETIME;
    assert!(ContactCode::decode(&far.encode().unwrap(), NOW).is_err());
}

fn admission(code: &ContactCode) -> (im_wire::Token, InviteKind) {
    let found = code.admission.as_ref().expect("admission");
    (found.group_id.clone(), found.kind)
}

#[test]
fn all_codes_for_one_group_decode_to_its_id() {
    let mut once = group_code();
    once.secret = Zeroizing::new([7; 32]);
    once.admission = Some(GroupAdmission {
        group_id: Fixed([9; 32]),
        kind: InviteKind::Once,
    });
    once.expires_at = NOW + LIFETIME;
    let link =
        ContactCode::decode(&group_code().encode().unwrap(), NOW).unwrap();
    let once = ContactCode::decode(&once.encode().unwrap(), NOW).unwrap();
    assert!(admission(&link).0 == admission(&once).0);
    assert_eq!(admission(&link).1, InviteKind::Link);
    assert_eq!(admission(&once).1, InviteKind::Once);
}

#[test]
fn two_groups_with_one_title_have_two_ids() {
    let mut other = group_code();
    other.admission = Some(GroupAdmission {
        group_id: Fixed([10; 32]),
        kind: InviteKind::Link,
    });
    let first =
        ContactCode::decode(&group_code().encode().unwrap(), NOW).unwrap();
    let second =
        ContactCode::decode(&other.encode().unwrap(), NOW).unwrap();
    assert_eq!(first.title, second.title);
    assert!(admission(&first).0 != admission(&second).0);
}

#[test]
fn the_group_id_is_sealed() {
    let bytes = raw(&group_code().encode().unwrap());
    assert!(!bytes.windows(32).any(|window| window == [9; 32]));
}

#[test]
fn a_group_code_needs_admission_and_a_direct_code_has_none() {
    let mut bad = group_code();
    bad.admission = None;
    assert!(bad.encode().is_err());
    let mut bad = code();
    bad.admission = group_code().admission;
    assert!(bad.encode().is_err());
}

#[test]
fn a_one_time_code_lives_one_day() {
    let mut once = group_code();
    once.admission = Some(GroupAdmission {
        group_id: Fixed([9; 32]),
        kind: InviteKind::Once,
    });
    once.expires_at = NOW + 2 * LIFETIME;
    assert!(ContactCode::decode(&once.encode().unwrap(), NOW).is_err());
}

#[test]
fn an_old_group_code_is_unsupported() {
    // The format before the group ID: a direct magic with kind 1.
    let mut bytes = raw(&code().encode().unwrap());
    bytes[8] = 1;
    bytes.extend_from_slice(&[0; 40]);
    let Err(error) = ContactCode::decode(&text(&bytes), NOW) else {
        panic!("an old group code must fail");
    };
    assert!(error.is::<UnsupportedCode>(), "{error}");
}

#[test]
fn an_expired_code_still_names_its_group() {
    let encoded = group_code().encode().unwrap();
    let late = NOW + 31 * LIFETIME;
    assert!(ContactCode::decode(&encoded, late).is_err());
    let read = ContactCode::read(&encoded).unwrap();
    assert!(admission(&read).0 == Fixed([9; 32]));
    assert!(read.check_expiry(late).is_err());
    assert!(read.check_expiry(NOW).is_ok());
}

#[test]
fn the_first_contact_formats_say_older_version() {
    for old in [b"IMINV003", b"IMINV004"] {
        let mut bytes = raw(&code().encode().unwrap());
        bytes[..8].copy_from_slice(old);
        let Err(error) = ContactCode::decode(&text(&bytes), NOW) else {
            panic!("an old code must fail");
        };
        assert!(error.is::<UnsupportedCode>(), "{error}");
    }
}
