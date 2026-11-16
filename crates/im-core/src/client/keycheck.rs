//! Key consistency: the signed key list of a gateway against the lists
//! that peers tell. Two lists with good signatures of one pin, one
//! counter, and other keys prove that the gateway shows different keys
//! to different people. A list that the gateway did not sign changes
//! nothing, so a peer cannot stop a gateway with a lie.

use super::gateway::{Gateway, GatewayProblem, Halt, SeenKey};
use im_wire::{KeyId, PublicKey, SignedKeyList, TokenKind};

/// Stops the gateway. The first proof stays: a later problem does not
/// replace it.
fn halt(
    gateway: &mut Gateway,
    problem: GatewayProblem,
    lists: Vec<SignedKeyList>,
) -> GatewayProblem {
    gateway.halted.get_or_insert(Halt { problem, chat: None, lists });
    problem
}

/// The two lists do not agree: one counter with other keys, or a
/// counter that went down.
fn disagree(held: &SignedKeyList, list: &SignedKeyList) -> bool {
    held.counter > list.counter
        || (held.counter == list.counter && !held.same_keys(list))
}

/// Checks a list that the gateway itself showed, with the public
/// keys of the reply. A good list becomes the held list. A problem
/// halts the gateway and changes no held list. A halted gateway takes
/// no list: only a person lifts the halt.
pub(super) fn check_list(
    gateway: &mut Gateway,
    list: SignedKeyList,
    publics: &[PublicKey],
) -> Result<(), GatewayProblem> {
    if let Some(halt) = &gateway.halted {
        return Err(halt.problem);
    }
    let sound = list.verify(&gateway.connection.pin).is_ok()
        && publics.len() == list.keys.len()
        && list
            .keys
            .iter()
            .zip(publics)
            .all(|(listed, public)| public.id() == listed.id);
    if !sound {
        return Err(halt(gateway, GatewayProblem::BadKey, Vec::new()));
    }
    let clash = [&gateway.list, &gateway.told]
        .into_iter()
        .flatten()
        .find(|held| disagree(held, &list))
        .cloned();
    if let Some(held) = clash {
        let lists = vec![held, list];
        return Err(halt(gateway, GatewayProblem::KeySplit, lists));
    }
    gateway.keys = list
        .keys
        .iter()
        .zip(publics)
        .map(|(listed, public)| SeenKey {
            kind: listed.kind,
            id: listed.id,
            public: public.clone(),
            starts_at: listed.starts_at,
            ends_at: listed.ends_at,
        })
        .collect();
    if gateway
        .told
        .as_ref()
        .is_some_and(|told| told.counter <= list.counter)
    {
        gateway.told = None;
    }
    gateway.list = Some(list);
    Ok(())
}

/// Checks a list that a peer told. Gives true when the gateway should
/// show its list soon. A list with a bad signature says nothing about
/// the gateway, and a halted gateway keeps its proof.
pub(super) fn check_told(
    gateway: &mut Gateway,
    list: SignedKeyList,
) -> Result<bool, GatewayProblem> {
    if gateway.halted.is_some()
        || list.verify(&gateway.connection.pin).is_err()
    {
        return Ok(false);
    }
    if let Some(held) = &gateway.list {
        if list.counter == held.counter {
            if held.same_keys(&list) {
                return Ok(false);
            }
            let lists = vec![held.clone(), list];
            return Err(halt(gateway, GatewayProblem::KeySplit, lists));
        }
        if list.counter < held.counter {
            return Ok(false);
        }
    }
    match &gateway.told {
        Some(told) if told.counter == list.counter => {
            if told.same_keys(&list) {
                return Ok(false);
            }
            let lists = vec![told.clone(), list];
            Err(halt(gateway, GatewayProblem::KeySplit, lists))
        }
        Some(told) if told.counter > list.counter => Ok(false),
        _ => {
            gateway.told = Some(list);
            Ok(true)
        }
    }
}

/// Whether the list that the gateway showed splits from the keys that
/// a right names: the list holds a key of the same kind and the same
/// period start with another ID. A named key that the list lacks, with
/// no key of its kind and start, is a turnover or an end of period and
/// no split; so is a newer key beside it. The right is unsigned, so
/// this halts nothing: the caller stops its own redeem only.
pub(super) fn named_split(
    gateway: &Gateway,
    kind: TokenKind,
    id: KeyId,
    starts_at: u64,
) -> bool {
    gateway.keys.iter().any(|key| {
        key.kind == kind && key.starts_at == starts_at && key.id != id
    })
}

/// Takes a list that a peer told in a chat. A gateway with no
/// registration of this profile takes none. A split names the chat.
pub(super) fn tell(
    gateway: &mut Gateway,
    chat: &str,
    list: SignedKeyList,
) {
    if gateway.registration.is_none() {
        return;
    }
    if check_told(gateway, list).is_err() {
        if let Some(halt) = &mut gateway.halted {
            halt.chat = Some(chat.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ConnectionInfo;
    use im_token::IssuerKey;
    use im_wire::{
        key_list_message, Blob, Fixed, ListedKey, Token, TokenKind,
    };
    use rand::rngs::OsRng;
    use rustls::{
        crypto::ring::sign::any_ecdsa_type,
        pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer},
        SignatureScheme,
    };
    use sha2::{Digest, Sha256};

    struct Identity {
        certificate: Vec<u8>,
        private_key: Vec<u8>,
    }

    fn identity() -> Identity {
        let made =
            rcgen::generate_simple_self_signed(vec!["localhost".into()])
                .unwrap();
        Identity {
            certificate: made.cert.der().to_vec(),
            private_key: made.signing_key.serialize_der(),
        }
    }

    fn pin(identity: &Identity) -> Token {
        Fixed(Sha256::digest(&identity.certificate).into())
    }

    fn sign(
        identity: &Identity,
        counter: u64,
        keys: Vec<ListedKey>,
    ) -> SignedKeyList {
        let der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            identity.private_key.as_slice(),
        ));
        let signer = any_ecdsa_type(&der)
            .unwrap()
            .choose_scheme(&[SignatureScheme::ECDSA_NISTP256_SHA256])
            .unwrap();
        let message = key_list_message(&pin(identity), counter, &keys);
        SignedKeyList {
            counter,
            keys,
            certificate: Blob::new(identity.certificate.clone()).unwrap(),
            signature: Blob::new(signer.sign(&message).unwrap()).unwrap(),
        }
    }

    /// A chat key and an invite key, new ones in each call.
    fn keys() -> (Vec<ListedKey>, Vec<PublicKey>) {
        let publics: Vec<PublicKey> = (0..2)
            .map(|_| IssuerKey::generate(&mut OsRng).public())
            .collect();
        let kinds = [TokenKind::Chat, TokenKind::Invite];
        let listed = publics
            .iter()
            .zip(kinds)
            .map(|(public, kind)| ListedKey {
                kind,
                id: public.id(),
                starts_at: 10,
                ends_at: 110,
                suite: im_wire::keylist::SUITE.to_string(),
            })
            .collect();
        (listed, publics)
    }

    fn gateway(identity: &Identity) -> Gateway {
        Gateway::new(
            0,
            ConnectionInfo {
                endpoint: "gw.test:7443".into(),
                pin: pin(identity),
            },
        )
    }

    /// A gateway that holds a list of counter 3.
    fn holding(identity: &Identity) -> (Gateway, Vec<ListedKey>) {
        let mut gateway = gateway(identity);
        let (listed, publics) = keys();
        let list = sign(identity, 3, listed.clone());
        assert_eq!(check_list(&mut gateway, list, &publics), Ok(()));
        (gateway, listed)
    }

    #[test]
    fn a_first_list_is_taken() {
        let id = identity();
        let mut gateway = gateway(&id);
        let (listed, publics) = keys();
        let list = sign(&id, 1, listed);
        assert_eq!(
            check_list(&mut gateway, list.clone(), &publics),
            Ok(())
        );
        assert_eq!(gateway.list, Some(list));
        assert_eq!(gateway.keys.len(), 2);
        assert_eq!(gateway.keys[0].public, publics[0]);
        assert_eq!(gateway.keys[1].kind, TokenKind::Invite);
        assert!(gateway.halted.is_none());
    }

    #[test]
    fn a_list_with_a_bad_signature_is_a_bad_key() {
        let id = identity();
        let mut gateway = gateway(&id);
        let (listed, publics) = keys();
        let mut list = sign(&id, 1, listed);
        list.counter += 1;
        assert_eq!(
            check_list(&mut gateway, list, &publics),
            Err(GatewayProblem::BadKey)
        );
        let halt = gateway.halted.unwrap();
        assert_eq!(halt.problem, GatewayProblem::BadKey);
        assert!(halt.chat.is_none());
        assert!(gateway.list.is_none());
        assert!(gateway.keys.is_empty());
    }

    #[test]
    fn a_public_key_that_does_not_hash_to_its_id_is_a_bad_key() {
        let id = identity();
        let mut gateway = gateway(&id);
        let (listed, mut publics) = keys();
        publics.swap(0, 1);
        let list = sign(&id, 1, listed.clone());
        assert_eq!(
            check_list(&mut gateway, list.clone(), &publics),
            Err(GatewayProblem::BadKey)
        );
        // Too few public keys are bad too.
        let mut other = self::gateway(&id);
        publics.truncate(1);
        assert_eq!(
            check_list(&mut other, list, &publics),
            Err(GatewayProblem::BadKey)
        );
        assert!(gateway.list.is_none() && other.list.is_none());
    }

    #[test]
    fn one_counter_with_other_keys_is_a_split() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let held = gateway.list.clone().unwrap();
        let (other, publics) = keys();
        let list = sign(&id, 3, other);
        assert_eq!(
            check_list(&mut gateway, list, &publics),
            Err(GatewayProblem::KeySplit)
        );
        assert_eq!(
            gateway.halted.unwrap().problem,
            GatewayProblem::KeySplit
        );
        assert_eq!(gateway.list, Some(held));
    }

    #[test]
    fn a_lower_counter_from_the_gateway_is_a_split() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let (other, publics) = keys();
        let list = sign(&id, 2, other);
        assert_eq!(
            check_list(&mut gateway, list, &publics),
            Err(GatewayProblem::KeySplit)
        );
        assert_eq!(gateway.list.unwrap().counter, 3);
    }

    #[test]
    fn a_higher_counter_replaces_the_list() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let (other, publics) = keys();
        let list = sign(&id, 4, other);
        assert_eq!(
            check_list(&mut gateway, list.clone(), &publics),
            Ok(())
        );
        assert_eq!(gateway.list, Some(list));
        assert_eq!(gateway.keys[0].public, publics[0]);
        assert!(gateway.halted.is_none());
    }

    #[test]
    fn a_told_list_with_one_counter_and_other_keys_is_a_split() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let (other, _) = keys();
        let told = sign(&id, 3, other);
        assert_eq!(
            check_told(&mut gateway, told),
            Err(GatewayProblem::KeySplit)
        );
        assert_eq!(
            gateway.halted.unwrap().problem,
            GatewayProblem::KeySplit
        );
        // The same list again is no problem.
        let (mut gateway, listed) = holding(&id);
        let same = sign(&id, 3, listed);
        assert_eq!(check_told(&mut gateway, same), Ok(false));
        assert!(gateway.halted.is_none() && gateway.told.is_none());
    }

    #[test]
    fn a_told_list_with_a_higher_counter_waits_for_the_gateway() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let (listed, publics) = keys();
        let told = sign(&id, 5, listed.clone());
        assert_eq!(check_told(&mut gateway, told.clone()), Ok(true));
        assert_eq!(gateway.told, Some(told.clone()));
        assert_eq!(gateway.list.as_ref().unwrap().counter, 3);
        // The gateway shows the same list: told goes.
        let mut shown = gateway.clone();
        assert_eq!(check_list(&mut shown, told.clone(), &publics), Ok(()));
        assert!(shown.told.is_none() && shown.halted.is_none());
        assert_eq!(shown.list, Some(told));
        // A lower counter than the told one is a split.
        let mut lower = gateway.clone();
        let (other, publics) = keys();
        let list = sign(&id, 4, other);
        assert_eq!(
            check_list(&mut lower, list, &publics),
            Err(GatewayProblem::KeySplit)
        );
        // The same counter with other keys is a split.
        let mut other_keys = gateway;
        let (other, publics) = keys();
        let list = sign(&id, 5, other);
        assert_eq!(
            check_list(&mut other_keys, list, &publics),
            Err(GatewayProblem::KeySplit)
        );
    }

    #[test]
    fn an_older_told_list_is_ignored() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let (other, _) = keys();
        let old = sign(&id, 2, other);
        assert_eq!(check_told(&mut gateway, old), Ok(false));
        assert!(gateway.told.is_none() && gateway.halted.is_none());
    }

    #[test]
    fn a_told_list_with_a_bad_signature_is_ignored() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let (other, _) = keys();
        let mut forged = sign(&id, 3, other.clone());
        forged.counter = 9;
        assert_eq!(check_told(&mut gateway, forged), Ok(false));
        // A list that another identity signed has a wrong pin.
        let stranger = identity();
        let foreign = sign(&stranger, 3, other);
        assert_eq!(check_told(&mut gateway, foreign), Ok(false));
        assert!(gateway.halted.is_none() && gateway.told.is_none());
        assert_eq!(gateway.list.unwrap().counter, 3);
    }

    #[test]
    fn a_split_keeps_both_lists() {
        let id = identity();
        let (mut gateway, _) = holding(&id);
        let held = gateway.list.clone().unwrap();
        let (other, _) = keys();
        let told = sign(&id, 3, other);
        assert!(check_told(&mut gateway, told.clone()).is_err());
        let halt = gateway.halted.clone().unwrap();
        assert_eq!(halt.lists, vec![held.clone(), told]);
        assert_eq!(gateway.list, Some(held));
        // A later list does not replace the proof.
        let (more, publics) = keys();
        let later = sign(&id, 4, more);
        assert_eq!(
            check_list(&mut gateway, later, &publics),
            Err(GatewayProblem::KeySplit)
        );
        assert_eq!(gateway.halted.unwrap().lists, halt.lists);
    }

    #[test]
    fn the_named_keys_of_the_list_are_no_split() {
        let id = identity();
        let (gateway, listed) = holding(&id);
        for key in &listed {
            assert!(!named_split(
                &gateway,
                key.kind,
                key.id,
                key.starts_at
            ));
        }
    }

    #[test]
    fn a_newer_key_beside_the_named_one_is_no_split() {
        let id = identity();
        let mut gateway = gateway(&id);
        let (mut listed, mut publics) = keys();
        let (newer, newer_publics) = keys();
        let named = listed.clone();
        // the list is ordered by kind, then by start
        let mut newer: Vec<_> = newer
            .into_iter()
            .map(|mut key| {
                key.starts_at = 60;
                key
            })
            .collect();
        listed.insert(1, newer.remove(0));
        listed.push(newer.remove(0));
        publics.insert(1, newer_publics[0].clone());
        publics.push(newer_publics[1].clone());
        let list = sign(&id, 4, listed);
        assert_eq!(check_list(&mut gateway, list, &publics), Ok(()));
        for key in &named {
            assert!(!named_split(
                &gateway,
                key.kind,
                key.id,
                key.starts_at
            ));
        }
    }

    #[test]
    fn a_named_key_that_left_the_list_is_no_split() {
        let id = identity();
        let (gateway, listed) = holding(&id);
        // another start: a turnover, not the same period
        assert!(!named_split(
            &gateway,
            TokenKind::Chat,
            KeyId([7; 32]),
            listed[0].starts_at + 1
        ));
    }

    #[test]
    fn another_key_of_the_same_period_is_a_split() {
        let id = identity();
        let (gateway, listed) = holding(&id);
        let other = KeyId([7; 32]);
        assert!(named_split(
            &gateway,
            TokenKind::Chat,
            other,
            listed[0].starts_at
        ));
        assert!(named_split(
            &gateway,
            TokenKind::Invite,
            other,
            listed[1].starts_at
        ));
        // the check halts nothing
        assert!(gateway.halted.is_none());
    }
}
