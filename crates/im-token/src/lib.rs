//! VOPRF access tokens: RFC 9497, VOPRF mode, ristretto255-SHA512.
//!
//! The client blinds a random input, the issuer evaluates a batch with
//! one proof, and the client unblinds it to a one-use `Token`. The
//! issuer is also the verifier: it computes the output again.

use anyhow::{anyhow, bail, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{CryptoRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use voprf::{
    BlindedElement, EvaluationElement, Group, Proof as VProof,
    Ristretto255, VoprfClient, VoprfServer,
};
use zeroize::{Zeroize, Zeroizing};

type Cs = Ristretto255;

/// SHA-256 of a serialized public key. All 32 bytes are kept: a short
/// ID would let a hostile gateway find two keys with one ID.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub struct KeyId(#[serde(with = "enc")] pub [u8; 32]);

/// One byte encoding for serde: base64url without padding, as strings.
mod enc {
    use super::{Engine, URL_SAFE_NO_PAD};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer, const N: usize>(
        v: &[u8; N],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.serialize_str(&URL_SAFE_NO_PAD.encode(v))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(
        d: D,
    ) -> Result<[u8; N], D::Error> {
        let text = String::deserialize(d)?;
        let bad = || serde::de::Error::custom("invalid byte field");
        if text.len() != (N * 4).div_ceil(3) {
            return Err(bad());
        }
        let v =
            URL_SAFE_NO_PAD.decode(text.as_bytes()).map_err(|_| bad())?;
        v.try_into().map_err(|_| bad())
    }
}

fn arr<const N: usize>(b: &[u8]) -> Result<[u8; N]> {
    b.try_into().map_err(|_| anyhow!("expected {N} bytes"))
}

fn err(e: voprf::Error) -> anyhow::Error {
    anyhow!("voprf: {e:?}")
}

/// A blinded element, sent by the client (32 bytes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blinded(#[serde(with = "enc")] [u8; 32]);

/// An evaluated element, sent by the issuer (32 bytes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evaluated(#[serde(with = "enc")] [u8; 32]);

/// The DLEQ proof of a batch (64 bytes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof(#[serde(with = "enc")] [u8; 64]);

/// The public key of an issuer (32 bytes, a valid group element).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PublicKey(#[serde(with = "enc")] [u8; 32]);

impl<'de> Deserialize<'de> for PublicKey {
    fn deserialize<D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Self, D::Error> {
        let raw: [u8; 32] = enc::deserialize(d)?;
        Self::from_bytes(&raw).map_err(serde::de::Error::custom)
    }
}

macro_rules! bytes_api {
    ($t:ident, $n:literal) => {
        impl $t {
            pub fn to_bytes(&self) -> [u8; $n] {
                self.0
            }

            pub fn from_bytes(b: &[u8]) -> Result<Self> {
                Ok(Self(arr(b)?))
            }
        }
    };
}
bytes_api!(Blinded, 32);
bytes_api!(Evaluated, 32);
bytes_api!(Proof, 64);

impl PublicKey {
    pub fn to_bytes(&self) -> [u8; 32] {
        self.0
    }

    /// Refuses bytes that are not a valid group element.
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        Cs::deserialize_elem(b).map_err(err)?;
        Ok(Self(arr(b)?))
    }

    /// The ID is the full SHA-256 of the public key. A client checks
    /// that a key it gets hashes to the ID it expects.
    pub fn id(&self) -> KeyId {
        KeyId(Sha256::digest(self.0).into())
    }

    fn elem(&self) -> Result<<Cs as Group>::Elem> {
        Cs::deserialize_elem(&self.0).map_err(err)
    }
}

/// The secret key of an issuer. It is zeroized on drop.
pub struct IssuerKey(VoprfServer<Cs>);

impl IssuerKey {
    pub fn generate<R: RngCore + CryptoRng>(rng: &mut R) -> Self {
        Self(VoprfServer::new(rng).expect("a key from a good generator"))
    }

    /// The 32 bytes of the secret scalar.
    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        // the serialized server is the scalar and then the public key
        let mut s = self.0.serialize();
        let out = Zeroizing::new(arr(&s.as_slice()[..32]).unwrap());
        s.as_mut_slice().zeroize();
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        Ok(Self(VoprfServer::new_with_key(b).map_err(err)?))
    }

    pub fn public(&self) -> PublicKey {
        let e = Cs::serialize_elem(self.0.get_public_key());
        PublicKey(e.as_slice().try_into().expect("32 bytes"))
    }

    pub fn id(&self) -> KeyId {
        self.public().id()
    }

    /// Evaluates a batch of blinded elements with one proof.
    pub fn evaluate<R: RngCore + CryptoRng>(
        &self,
        blinded: &[Blinded],
        rng: &mut R,
    ) -> Result<(Vec<Evaluated>, Proof)> {
        let mut els = Vec::with_capacity(blinded.len());
        for b in blinded {
            els.push(
                BlindedElement::<Cs>::deserialize(&b.0).map_err(err)?,
            );
        }
        let r = self.0.batch_blind_evaluate(rng, &els).map_err(err)?;
        let ev = r
            .messages
            .iter()
            .map(|m| Evaluated(arr(m.serialize().as_slice()).unwrap()))
            .collect();
        Ok((ev, Proof(arr(r.proof.serialize().as_slice())?)))
    }

    /// Computes the output again and compares it in constant time.
    pub fn verify(&self, token: &Token) -> bool {
        match self.0.evaluate(&token.input) {
            Ok(out) => {
                let diff = out
                    .iter()
                    .zip(token.output.iter())
                    .fold(0u8, |a, (x, y)| a | (x ^ y));
                out.len() == 64 && diff == 0
            }
            Err(_) => false,
        }
    }
}

/// The client state of one blinded token. It is zeroized on drop.
pub struct BlindState {
    client: VoprfClient<Cs>,
    input: Zeroizing<[u8; 32]>,
}

/// A token of one use: a random input and the VOPRF output for it. An
/// unspent token is a bearer secret: Debug hides it, drop zeroizes it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    #[serde(with = "enc")]
    pub input: [u8; 32],
    #[serde(with = "enc")]
    pub output: [u8; 64],
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        self.input.zeroize();
        self.output.zeroize();
    }
}

impl Token {
    /// The key of the spent set: SHA-256 of the input.
    pub fn spent_id(&self) -> [u8; 32] {
        Sha256::digest(self.input).into()
    }
}

/// Blinds a new random input.
pub fn blind<R: RngCore + CryptoRng>(
    rng: &mut R,
) -> Result<(Blinded, BlindState)> {
    let mut input = Zeroizing::new([0u8; 32]);
    rng.fill_bytes(&mut *input);
    let r = VoprfClient::<Cs>::blind(&*input, rng).map_err(err)?;
    let blinded = Blinded(arr(r.message.serialize().as_slice())?);
    Ok((blinded, BlindState { client: r.state, input }))
}

/// Checks the proof and unblinds one evaluated element.
pub fn finalize(
    state: BlindState,
    evaluated: &Evaluated,
    proof: &Proof,
    public: &PublicKey,
) -> Result<Token> {
    let mut v = finalize_batch(
        vec![state],
        std::slice::from_ref(evaluated),
        proof,
        public,
    )?;
    Ok(v.remove(0))
}

/// Checks one proof for a batch and unblinds all elements.
pub fn finalize_batch(
    states: Vec<BlindState>,
    evaluated: &[Evaluated],
    proof: &Proof,
    public: &PublicKey,
) -> Result<Vec<Token>> {
    if states.len() != evaluated.len() {
        bail!("the batch sizes differ");
    }
    let clients: Vec<_> =
        states.iter().map(|s| s.client.clone()).collect();
    let inputs: Zeroizing<Vec<[u8; 32]>> =
        Zeroizing::new(states.iter().map(|s| *s.input).collect());
    let mut msgs = Vec::with_capacity(evaluated.len());
    for e in evaluated {
        msgs.push(
            EvaluationElement::<Cs>::deserialize(&e.0).map_err(err)?,
        );
    }
    let p = VProof::<Cs>::deserialize(&proof.0).map_err(err)?;
    let outs = VoprfClient::<Cs>::batch_finalize(
        &*inputs,
        &clients,
        &msgs,
        &p,
        public.elem()?,
    )
    .map_err(err)?;
    let mut tokens = Vec::with_capacity(inputs.len());
    for (input, out) in inputs.iter().zip(outs) {
        let mut out = out.map_err(err)?;
        let output = arr(out.as_slice());
        out.as_mut_slice().zeroize();
        tokens.push(Token { input: *input, output: output? });
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::OsRng;

    // RFC 9497 appendix A.1.2 (ristretto255-SHA512, VOPRF mode).
    const SK: &str = "e6f73f344b79b379f1a0dd37e07ff62e38d9f71345ce62ae\
                      3a9bc60b04ccd909";
    const PK: &str = "c803e2cc6b05fc15064549b5920659ca4a77b2cca6f04f6b\
                      357009335476ad4e";

    // A fixed generator: fill_bytes copies the bytes, rest stays zero.
    struct Fixed(Vec<u8>);
    impl rand::RngCore for Fixed {
        fn next_u32(&mut self) -> u32 {
            unimplemented!()
        }
        fn next_u64(&mut self) -> u64 {
            unimplemented!()
        }
        fn fill_bytes(&mut self, dest: &mut [u8]) {
            let n = dest.len().min(self.0.len());
            dest[..n].copy_from_slice(&self.0[..n]);
        }
        fn try_fill_bytes(
            &mut self,
            d: &mut [u8],
        ) -> Result<(), rand::Error> {
            self.fill_bytes(d);
            Ok(())
        }
    }
    impl rand::CryptoRng for Fixed {}

    fn h(s: &str) -> Vec<u8> {
        hex::decode(s).unwrap()
    }

    // vectors: (blinded, evaluated, proof, proof random scalar)
    fn check(blinded: &[&str], evaluated: &[&str], proof: &str, r: &str) {
        let key = IssuerKey::from_bytes(&h(SK)).unwrap();
        assert_eq!(key.public().to_bytes().to_vec(), h(PK));
        let b: Vec<Blinded> = blinded
            .iter()
            .map(|s| Blinded::from_bytes(&h(s)).unwrap())
            .collect();
        let (ev, pr) = key.evaluate(&b, &mut Fixed(h(r))).unwrap();
        for (e, want) in ev.iter().zip(evaluated) {
            assert_eq!(e.to_bytes().to_vec(), h(want));
        }
        assert_eq!(pr.to_bytes().to_vec(), h(proof));
    }

    // finalized Output of the vectors with their fixed blind (A.1.2.1/2)
    fn check_output(
        input: &str,
        blinded: &str,
        ev: &str,
        proof: &str,
        out: &str,
    ) {
        let blind =
            Cs::deserialize_scalar(&h("64d37aed22a27f5191de1c1d69fadb89\
             9d8862b58eb4220029e036ec4c1f6706"))
            .unwrap();
        let input = h(input);
        let r = VoprfClient::<Cs>::deterministic_blind_unchecked(
            &input, blind,
        )
        .unwrap();
        assert_eq!(r.message.serialize().to_vec(), h(blinded));
        let ev = EvaluationElement::<Cs>::deserialize(&h(ev)).unwrap();
        let proof = VProof::<Cs>::deserialize(&h(proof)).unwrap();
        let pk = PublicKey::from_bytes(&h(PK)).unwrap().elem().unwrap();
        let got = r.state.finalize(&input, &ev, &proof, pk).unwrap();
        assert_eq!(got.to_vec(), h(out));
    }

    #[test]
    fn the_rfc_9497_vectors_hold() {
        // A.1.2.1, test vector 1, batch size 1
        check(
            &["863f330cc1a1259ed5a5998a23acfd37\
              fb4351a793a5b3c090b642ddc439b945"],
            &["aa8fa048764d5623868679402ff6108d\
              2521884fa138cd7f9c7669a9a014267e"],
            "ddef93772692e535d1a53903db243673\
             55cc2cc78de93b3be5a8ffcc6985\
             dd066d4346421d17bf5117a2a1ff0fcb\
             2a759f58a539dfbe857a40bce4cf49ec600d",
            "222a5e897cf59db8145db8d16e597e8f\
             acb80ae7d4e26d9881aa6f61d645fc0e",
        );
        // A.1.2.2, test vector 2, batch size 1
        check(
            &["cc0b2a350101881d8a4cba4c80241d74\
              fb7dcbfde4a61fde2f91443c2bf9ef0c"],
            &["60a59a57208d48aca71e9e850d22674b\
              611f752bed48b36f7a91b372bd7ad468"],
            "401a0da6264f8cf45bb2f5264bc31e10\
             9155600babb3cd4e5af7d181a2c9\
             dc0a67154fabf031fd936051dec80b0b\
             6ae29c9503493dde7393b722eafdf5a50b02",
            "222a5e897cf59db8145db8d16e597e8f\
             acb80ae7d4e26d9881aa6f61d645fc0e",
        );
        check_output(
            "00",
            "863f330cc1a1259ed5a5998a23acfd37\
             fb4351a793a5b3c090b642ddc439b945",
            "aa8fa048764d5623868679402ff6108d\
             2521884fa138cd7f9c7669a9a014267e",
            "ddef93772692e535d1a53903db24367355cc2cc78de93b3be5a8ffcc6985\
             dd066d4346421d17bf5117a2a1ff0fcb2a\
             759f58a539dfbe857a40bce4cf49ec600d",
            "b58cfbe118e0cb94d79b5fd6a6dafb98764dff49c14e1770b566e42402da\
             1a7da4d8527693914139caee5bd03903af\
             43a491351d23b430948dd50cde10d32b3c",
        );
        check_output(
            "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
            "cc0b2a350101881d8a4cba4c80241d74\
             fb7dcbfde4a61fde2f91443c2bf9ef0c",
            "60a59a57208d48aca71e9e850d22674b\
             611f752bed48b36f7a91b372bd7ad468",
            "401a0da6264f8cf45bb2f5264bc31e109155600babb3cd4e5af7d181a2c9\
             dc0a67154fabf031fd936051dec80b0b6a\
             e29c9503493dde7393b722eafdf5a50b02",
            "8a9a2f3c7f085b65933594309041fc1898d42d0858e59f90814ae90571a6\
             df60356f4610bf816f27afdd84f47719e4\
             80906d27ecd994985890e5f539e7ea74b6",
        );
        // A.1.2.3, test vector 3, batch size 2 (one proof)
        check(
            &[
                "863f330cc1a1259ed5a5998a23acfd37\
                 fb4351a793a5b3c090b642ddc439b945",
                "90a0145ea9da29254c3a56be4fe18546\
                 5ebb3bf2a1801f7124bbbadac751e654",
            ],
            &[
                "aa8fa048764d5623868679402ff6108d\
                 2521884fa138cd7f9c7669a9a014267e",
                "cc5ac221950a49ceaa73c8db41b82c20\
                 372a4c8d63e5dded2db920b7eee36a2a",
            ],
            "cc203910175d786927eeb44ea8473280\
             47892ddf8590e723c37205cb7460\
             0b0a5ab5337c8eb4ceae0494c2cf8952\
             9dcf94572ed267473d567aeed6ab873dee08",
            "419c4f4f5052c53c45f3da494d2b67b2\
             20d02118e0857cdbcf037f9ea84bbe0c",
        );
    }

    #[test]
    fn a_finalized_token_verifies() {
        let key = IssuerKey::generate(&mut OsRng);
        let (b, s) = blind(&mut OsRng).unwrap();
        let (ev, proof) = key.evaluate(&[b], &mut OsRng).unwrap();
        let t = finalize(s, &ev[0], &proof, &key.public()).unwrap();
        assert!(key.verify(&t));
        assert_eq!(t.spent_id().len(), 32);
    }

    #[test]
    fn a_token_of_another_key_fails() {
        let key = IssuerKey::generate(&mut OsRng);
        let other = IssuerKey::generate(&mut OsRng);
        let (b, s) = blind(&mut OsRng).unwrap();
        let (ev, proof) = key.evaluate(&[b], &mut OsRng).unwrap();
        let t = finalize(s, &ev[0], &proof, &key.public()).unwrap();
        assert!(!other.verify(&t));
        assert_ne!(key.id(), other.id());
        // the proof of another key does not finalize
        let (b, s) = blind(&mut OsRng).unwrap();
        let (ev, proof) = key.evaluate(&[b], &mut OsRng).unwrap();
        assert!(finalize(s, &ev[0], &proof, &other.public()).is_err());
    }

    #[test]
    fn a_changed_token_fails() {
        let key = IssuerKey::generate(&mut OsRng);
        let (b, s) = blind(&mut OsRng).unwrap();
        let (ev, proof) = key.evaluate(&[b], &mut OsRng).unwrap();
        let t = finalize(s, &ev[0], &proof, &key.public()).unwrap();
        let mut a = t.clone();
        a.input[0] ^= 1;
        let mut c = t.clone();
        c.output[63] ^= 1;
        assert!(key.verify(&t));
        assert!(!key.verify(&a));
        assert!(!key.verify(&c));
    }

    #[test]
    fn a_batch_of_50_verifies_with_one_proof() {
        let key = IssuerKey::generate(&mut OsRng);
        let (bl, st): (Vec<_>, Vec<_>) =
            (0..50).map(|_| blind(&mut OsRng).unwrap()).unzip();
        let (ev, proof) = key.evaluate(&bl, &mut OsRng).unwrap();
        assert_eq!(ev.len(), 50);
        let tokens =
            finalize_batch(st, &ev, &proof, &key.public()).unwrap();
        assert_eq!(tokens.len(), 50);
        assert!(tokens.iter().all(|t| key.verify(t)));
        let mut ids: Vec<_> = tokens.iter().map(Token::spent_id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 50);
    }

    #[test]
    fn a_key_id_is_the_full_hash() {
        let key = IssuerKey::generate(&mut OsRng);
        let d = Sha256::digest(key.public().to_bytes());
        assert_eq!(key.id().0.len(), 32);
        assert_eq!(key.id().0.as_slice(), d.as_slice());
        // a client checks that a key it gets hashes to the expected ID
        let got = PublicKey::from_bytes(&key.public().to_bytes()).unwrap();
        assert_eq!(got.id(), key.id());
        let other = IssuerKey::generate(&mut OsRng).public();
        assert_ne!(other.id(), key.id());
    }

    #[test]
    fn an_invalid_public_key_is_refused() {
        assert!(PublicKey::from_bytes(&[0xff; 32]).is_err());
        assert!(PublicKey::from_bytes(&[1u8; 31]).is_err());
        let bad = format!("\"{}\"", URL_SAFE_NO_PAD.encode([0xffu8; 32]));
        assert!(serde_json::from_str::<PublicKey>(&bad).is_err());
    }

    #[test]
    fn a_token_hides_its_bytes_in_debug() {
        let t = Token { input: [7; 32], output: [9; 64] };
        let text = format!("{t:?}");
        assert!(text.contains("redacted"));
        assert!(!text.contains('7') && !text.contains('9'));
    }

    #[test]
    fn bytes_travel_as_base64url_strings() {
        let key = IssuerKey::generate(&mut OsRng);
        let (b, s) = blind(&mut OsRng).unwrap();
        let (ev, proof) =
            key.evaluate(std::slice::from_ref(&b), &mut OsRng).unwrap();
        let t = finalize(s, &ev[0], &proof, &key.public()).unwrap();
        fn rt<T>(v: &T) -> String
        where
            T: Serialize + PartialEq + fmt::Debug,
            T: for<'a> Deserialize<'a>,
        {
            let j = serde_json::to_string(v).unwrap();
            assert_eq!(&serde_json::from_str::<T>(&j).unwrap(), v);
            j
        }
        let j = rt(&b);
        assert_eq!(
            j,
            format!("\"{}\"", URL_SAFE_NO_PAD.encode(b.to_bytes()))
        );
        rt(&ev[0]);
        rt(&proof);
        rt(&key.public());
        rt(&key.id());
        let j = rt(&t);
        assert!(j.contains(&URL_SAFE_NO_PAD.encode(t.input)));
        assert!(
            serde_json::from_str::<Token>("{\"input\":\"AA\"}").is_err()
        );
    }

    #[test]
    fn the_key_round_trips_and_has_an_id() {
        let key = IssuerKey::generate(&mut OsRng);
        let back = IssuerKey::from_bytes(&key.to_bytes()[..]).unwrap();
        assert_eq!(key.id(), back.id());
        assert_eq!(key.public().to_bytes(), back.public().to_bytes());
        use sha2::{Digest, Sha256};
        let d = Sha256::digest(key.public().to_bytes());
        assert_eq!(key.id().0, d.as_slice());
    }
}
