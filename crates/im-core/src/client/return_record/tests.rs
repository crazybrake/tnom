use super::*;
use crate::chat_crypto::tests::{self as direct, Pair};
use crate::group::device::{sign_numbered, LinkKind, Numbered};
use im_wire::Fixed;

fn numbered(kind: LinkKind) -> Numbered {
    Numbered { number: 7, kind }
}

/// A key package of a new leaf of the first person of the pair.
fn package(
    pair: &mut Pair,
    gid: &[u8],
    kind: LinkKind,
) -> Result<(direct::Device, KeyPackage)> {
    let key = pair.a_key.clone();
    let root =
        pair.a.transaction(|conn| Ok(direct::signer_of(conn, &key)))?;
    direct::device_package_with(|id| {
        sign_numbered(&root, gid, id, numbered(kind)).map(Some)
    })
}

#[test]
fn a_request_reads_back_only_in_its_group() -> Result<()> {
    let mut pair = direct::pair()?;
    let gid = pair.gid.clone();
    let (device, new) = package(&mut pair, &gid, LinkKind::Return)?;
    let record = request_record(&new)?;
    let read = read_request(&gid, record.data()).expect("a request");
    assert!(read.root.0 == pair.a_key && read.leaf.0 == device.key);
    assert_eq!(read.number, 7);
    let again = check_request(&gid, read.package.data());
    assert!(again == Some(read));
    assert!(read_request(&[9; 32], record.data()).is_none());
    assert!(is_request(record.data()) && !is_answer(record.data()));
    assert!(record.data().len() < MAX_REQUEST / 2);
    Ok(())
}

#[test]
fn a_bad_request_is_refused() -> Result<()> {
    let mut pair = direct::pair()?;
    let gid = pair.gid.clone();
    // the link of a normal device, and a package with no link
    let (_, device) = package(&mut pair, &gid, LinkKind::Device)?;
    let (_, plain) = direct::device_package_with(|_| Ok(None))?;
    for bad in [device, plain] {
        let record = request_record(&bad)?;
        assert!(read_request(&gid, record.data()).is_none());
    }
    let (_, good) = package(&mut pair, &gid, LinkKind::Return)?;
    let good = request_record(&good)?.data().to_vec();
    assert!(read_request(&gid, &good).is_some());
    // each changed byte breaks the form, a signature, or the magic
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert!(read_request(&gid, &bad).is_none(), "byte {at}");
    }
    let mut long = good.clone();
    long.push(0);
    assert!(read_request(&gid, &long).is_none());
    assert!(read_request(&gid, &good[4..]).is_none());
    assert!(read_request(&gid, &[]).is_none());
    Ok(())
}

#[test]
fn an_ended_package_is_refused() -> Result<()> {
    use openmls::prelude::Lifetime;
    let mut pair = direct::pair()?;
    let (gid, key) = (pair.gid.clone(), pair.a_key.clone());
    let link = numbered(LinkKind::Return);
    for (from, until, good) in [
        (1, u64::MAX, true),
        (1, 2, false),
        (u64::MAX - 1, u64::MAX, false),
    ] {
        let life = Lifetime::init(from, until);
        let package = pair.a.transaction(|conn| {
            let root = direct::signer_of(conn, &key);
            chat_crypto::tests::package_with_life(conn, life, |id| {
                sign_numbered(&root, &gid, id, link)
            })
        })?;
        let record = request_record(&package)?;
        let read = read_request(&gid, record.data());
        assert_eq!(read.is_some(), good, "{from}..{until}");
    }
    Ok(())
}

#[test]
fn an_answer_opens_only_with_its_leaf() -> Result<()> {
    let Pair { directory: _home, mut a, mut b, gid, a_key, b_key } =
        direct::pair()?;
    let (to, other) = (MemberId(a_key), MemberId(b_key));
    let answer = Answer {
        welcome: Blob::new(b"welcome".to_vec())?,
        access: WelcomeAccess { write: Fixed([1; 32]), manage: None },
        caps: vec![(other.clone(), BTreeSet::from(["x".to_owned()]))],
    };
    let sealed =
        b.transaction(|conn| seal_answer(conn, &gid, &to, &answer))?;
    assert!(is_answer(sealed.data()) && !is_request(sealed.data()));
    // the server sees no token
    assert!(!sealed.data().windows(8).any(|part| part == [1; 8]));
    let opened = a
        .transaction(|conn| open_answer(conn, &gid, &to, sealed.data()))?
        .expect("an answer");
    assert_eq!(opened.welcome.data(), b"welcome");
    assert!(opened.access.write == Fixed([1; 32]));
    assert!(opened.access.manage.is_none() && opened.caps == answer.caps);
    // another leaf skips it, and cannot open it under its own name
    let mut open = |payload: &[u8]| {
        b.transaction(|conn| open_answer(conn, &gid, &other, payload))
    };
    assert!(open(sealed.data())?.is_none());
    assert!(open(b"IMRA")?.is_none());
    let mut renamed = sealed.data().to_vec();
    renamed[4..36].copy_from_slice(&other.0 .0);
    assert!(open(&renamed).is_err());
    // the seal names the group
    let moved = a.transaction(|conn| {
        open_answer(conn, &[9; 32], &to, sealed.data())
    });
    assert!(moved.is_err());
    // a leaf that is not in the group gets nothing
    let gone = MemberId(Fixed([5; 32]));
    let made =
        b.transaction(|conn| seal_answer(conn, &gid, &gone, &answer));
    assert!(made.is_err());
    Ok(())
}
