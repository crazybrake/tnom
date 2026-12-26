use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_core::group::contact::{
    open_refusal, open_request, seal_refusal, seal_request,
    seal_request_bytes, ContactCode, GroupAdmission, JoinRequest,
    RefusalReason, UnsupportedCode, LIFETIME, REQUEST_VERSION,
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
        right: None,
        note: None,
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

/// The body inside the envelope of a code: the magic first.
fn raw(text: &str) -> Vec<u8> {
    im_wire::envelope::open(text).unwrap().to_vec()
}

/// A body in the envelope.
fn text(bytes: &[u8]) -> String {
    im_wire::envelope::seal(bytes).unwrap().to_string()
}

/// A body in the plain form before the envelope.
fn plain(bytes: &[u8]) -> String {
    format!("tnom:{}", URL_SAFE_NO_PAD.encode(bytes))
}

fn request(size: usize) -> JoinRequest {
    JoinRequest {
        version: REQUEST_VERSION,
        key_package: vec![7; size],
        note: None,
    }
}

#[test]
fn a_code_round_trips_and_is_canonical() {
    let text = code().encode().unwrap();
    assert!(text.starts_with("tnom:"));
    let decoded = ContactCode::decode(&text, NOW).unwrap();
    assert_eq!(decoded.endpoint, "127.0.0.1:7443");
    assert!(decoded.join_box == Fixed([2; 32]));
    assert_eq!(*decoded.secret, [4; 32]);
    // A fresh salt each time; the body inside is the same.
    assert_eq!(raw(&decoded.encode().unwrap()), raw(&text));
}

#[test]
fn changed_truncated_or_padded_codes_fail() {
    let text = code().encode().unwrap();
    let cut = &text[..text.len() - 3];
    let padded = format!("{}=", text.as_str());
    let longer = format!("{}A", text.as_str());
    let other = text.replacen("tnom:", "im1:", 1);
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
    // The format before the group ID: the plain magic IMINV005 with
    // kind 1.
    let mut bytes = raw(&code().encode().unwrap());
    bytes[..8].copy_from_slice(b"IMINV005");
    bytes[8] = 1;
    bytes.extend_from_slice(&[0; 40]);
    let Err(error) = ContactCode::decode(&plain(&bytes), NOW) else {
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
    for old in [b"IMINV003", b"IMINV004", b"IMINV005", b"IMINV006"] {
        let mut bytes = raw(&code().encode().unwrap());
        bytes[..8].copy_from_slice(old);
        for form in [text(&bytes), plain(&bytes)] {
            let Err(error) = ContactCode::decode(&form, NOW) else {
                panic!("an old code must fail");
            };
            assert!(error.is::<UnsupportedCode>(), "{error}");
        }
    }
}

fn right_of(code: &ContactCode) -> im_wire::AccessRight {
    im_wire::AccessRight {
        endpoint: code.endpoint.clone(),
        pin: code.pin.clone(),
        right: Fixed([5; 32]),
        expires_at: code.expires_at,
        chat_key: im_wire::KeyId([6; 32]),
        invite_key: im_wire::KeyId([7; 32]),
        chat_start: 11,
        invite_start: 12,
    }
}

fn personal_code() -> ContactCode {
    let mut personal = code();
    personal.right = Some(right_of(&personal));
    personal
}

#[test]
fn a_personal_code_round_trips_with_its_right() {
    let text = personal_code().encode().unwrap();
    let bytes = raw(&text);
    assert_eq!(&bytes[..8], b"IMINV010");
    let decoded = ContactCode::decode(&text, NOW).unwrap();
    assert_eq!(decoded.right, personal_code().right);
    assert_eq!(decoded.kind, GroupKind::Direct);
    assert_eq!(raw(&decoded.encode().unwrap()), bytes);
    // a code with no right has the magic IMINV008
    assert_eq!(&raw(&code().encode().unwrap())[..8], b"IMINV008");
    assert_eq!(&raw(&group_code().encode().unwrap())[..8], b"IMINV009");
}

#[test]
fn a_direct_code_and_a_personal_code_have_one_length() {
    let direct = code().encode().unwrap();
    let personal = personal_code().encode().unwrap();
    assert_eq!(direct.len(), personal.len());
    assert_ne!(raw(&direct).len(), raw(&personal).len());
}

#[test]
fn an_old_plain_personal_code_is_older() {
    // The layout of IMINV007 is the body of today with the old magic,
    // in the plain form before the envelope.
    let mut bytes = raw(&personal_code().encode().unwrap());
    bytes[..8].copy_from_slice(b"IMINV007");
    let old = plain(&bytes);
    let Err(error) = ContactCode::read(&old) else {
        panic!("an old plain code must fail");
    };
    assert!(error.is::<UnsupportedCode>(), "{error}");
    assert_eq!(
        im_core::client::preview_code(&old),
        Err(im_core::client::JoinProblem::Unsupported)
    );
    // An old magic in the envelope is older too.
    let Err(error) = ContactCode::read(&text(&bytes)) else {
        panic!("an old magic must fail");
    };
    assert!(error.is::<UnsupportedCode>(), "{error}");
}

#[test]
fn a_right_must_match_its_code() {
    for change in [0, 1, 2] {
        let mut bad = personal_code();
        let right = bad.right.as_mut().unwrap();
        match change {
            0 => right.expires_at += 1,
            1 => right.pin = Fixed([9; 32]),
            _ => right.endpoint = "other:1".into(),
        }
        assert!(bad.encode().is_err());
    }
    let mut group = group_code();
    group.right = Some(right_of(&group));
    assert!(group.encode().is_err());
}

#[test]
fn a_personal_code_with_a_cut_or_an_extra_byte_fails() {
    let bytes = raw(&personal_code().encode().unwrap());
    assert!(ContactCode::read(&text(&bytes[..bytes.len() - 1])).is_err());
    let mut long = bytes.clone();
    long.push(0);
    assert!(ContactCode::read(&text(&long)).is_err());
    // the kind byte of a group does not fit this magic
    let mut group = bytes;
    group[8] = 1;
    assert!(ContactCode::read(&text(&group)).is_err());
}

#[test]
fn a_group_magic_with_the_direct_kind_fails() {
    let mut bytes = raw(&code().encode().unwrap());
    bytes[..8].copy_from_slice(b"IMINV009");
    assert!(ContactCode::read(&text(&bytes)).is_err());
    // the same for a code with a right
    let mut bytes = raw(&personal_code().encode().unwrap());
    bytes[..8].copy_from_slice(b"IMINV009");
    assert!(ContactCode::read(&text(&bytes)).is_err());
}

#[test]
fn a_join_request_with_an_unknown_field_opens() {
    let json = br#"{"version":1,"key_package":[1],"later":true}"#;
    let sealed = seal_request_bytes(&[4; 32], json).unwrap();
    let opened = open_request(&[4; 32], &sealed).unwrap();
    assert_eq!(opened.key_package, vec![1]);
    assert_eq!(opened.note, None);
}

#[test]
fn a_join_request_of_another_version_is_refused() {
    let json = br#"{"version":2,"key_package":[1]}"#;
    let sealed = seal_request_bytes(&[4; 32], json).unwrap();
    assert!(open_request(&[4; 32], &sealed).is_err());
}

#[test]
fn a_join_request_keeps_its_note() {
    let mut asked = request(10);
    asked.note = Some("anna".to_owned());
    let sealed = seal_request(&[4; 32], &asked).unwrap();
    let opened = open_request(&[4; 32], &sealed).unwrap();
    assert_eq!(opened.note.as_deref(), Some("anna"));
}

#[test]
fn a_refusal_opens_only_for_its_request() {
    let sealed =
        seal_refusal(&[4; 32], &[1, 2, 3], RefusalReason::Refused)
            .unwrap();
    assert_eq!(
        open_refusal(&[4; 32], &sealed, &[1, 2, 3]),
        Some(RefusalReason::Refused)
    );
    assert!(open_refusal(&[4; 32], &sealed, &[1, 2, 4]).is_none());
    assert!(open_refusal(&[5; 32], &sealed, &[1, 2, 3]).is_none());
    // A join request under the same secret is no refusal.
    let request = seal_request(&[4; 32], &request(3)).unwrap();
    assert!(open_refusal(&[4; 32], &request, &[0; 3]).is_none());
}

#[test]
fn a_note_round_trips_in_a_direct_code() {
    let mut with_note = code();
    with_note.note = Some("from work".into());
    let coded = with_note.encode().unwrap();
    assert_eq!(&raw(&coded)[..8], b"IMINV008");
    let read = ContactCode::decode(&coded, NOW).unwrap();
    assert_eq!(read.note.as_deref(), Some("from work"));
    assert_eq!(
        im_core::client::preview_code(&coded),
        Ok(im_core::client::CodePreview::Direct {
            note: Some("from work".into()),
            access: false
        })
    );
    // a code with no note ends with a zero length
    let bytes = raw(&code().encode().unwrap());
    assert_eq!(*bytes.last().unwrap(), 0);
    assert_eq!(ContactCode::read(&text(&bytes)).unwrap().note, None);
}

#[test]
fn a_note_round_trips_in_a_personal_code() {
    let mut personal = personal_code();
    personal.note = Some("Ann".into());
    let text = personal.encode().unwrap();
    assert_eq!(&raw(&text)[..8], b"IMINV010");
    let read = ContactCode::decode(&text, NOW).unwrap();
    assert_eq!(read.note.as_deref(), Some("Ann"));
    assert_eq!(read.right, personal.right);
}

#[test]
fn a_note_has_the_limit_of_a_title() {
    let mut direct = code();
    direct.note = Some("я".repeat(32));
    let read = ContactCode::decode(&direct.encode().unwrap(), NOW);
    assert_eq!(read.unwrap().note, direct.note);
}

#[test]
fn a_bad_note_is_refused_on_encode_and_reads_as_none() {
    for bad in ["", "   ", "a\nb", &"x".repeat(65)] {
        let mut direct = code();
        direct.note = Some(bad.to_owned());
        assert!(direct.encode().is_err(), "{bad:?}");
    }
    // a group code holds no note
    let mut group = group_code();
    group.note = Some("x".into());
    assert!(group.encode().is_err());
    // a code from a peer that sent an invalid note is still usable
    let mut bytes = raw(&code().encode().unwrap());
    bytes.pop();
    let note = b"a\nb";
    bytes.push(note.len() as u8);
    bytes.extend_from_slice(note);
    let read = ContactCode::read(&text(&bytes)).unwrap();
    assert_eq!(read.note, None);
    // a note that is cut short fails
    bytes.pop();
    assert!(ContactCode::read(&text(&bytes)).is_err());
}

#[test]
fn a_voucher_is_previewed_as_a_voucher() {
    use im_core::client::{preview_code, CodePreview};
    use im_wire::voucher::VoucherCode;
    let voucher = VoucherCode {
        endpoint: "gw.test:7443".into(),
        pin: Fixed([1; 32]),
        right: Fixed([2; 32]),
    };
    let coded = voucher.encode();
    assert_eq!(
        preview_code(&coded),
        Ok(CodePreview::Voucher { server: "gw.test".into() })
    );
}
