# standards of the project

## status and scope

this document names each standard that the project uses, the choice that it
supports, and the place in the code. where the project departs from a
default, the reason is written. a standard that the code does not follow is
not listed as followed. "not checked" means that nobody has compared the
code with the standard.

## MLS, RFC 9420

- choice: end-to-end encrypted chats and groups with forward secrecy and
  post-compromise security, with no new protocol of our own.
- suite: `MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519`, the constant
  `SUITE` in `crates/im-core/src/chat_crypto/mod.rs`.
- library: OpenMLS, pinned with `=` in `Cargo.toml`.
- departure: none known. the interoperability with other MLS clients is not
  checked. the chat rules (names, caps, group state) are extensions of the
  project, not part of the RFC.

## HPKE, RFC 9180

- choice: the sealed reply of a device link, so that only the new device
  can read it.
- place: `REPLY_HPKE` in `crates/im-core/src/group/link_code.rs`. KEM
  DHKEM(X25519), KDF HKDF-SHA256, AEAD ChaCha20-Poly1305. the key pair is
  derived and the reply is sealed and opened with the OpenMLS crypto
  provider.
- the MLS suite uses HPKE inside the library as RFC 9420 requires.

## Ed25519, RFC 8032

- choice: signing keys of MLS members and devices.
- place: the signature scheme of the MLS suite above. device links are
  checked with `verify_strict` of `ed25519-dalek` in
  `crates/im-core/src/group/device.rs`.
- departure: none known. the strict check is stricter than RFC 8032.

## ChaCha20-Poly1305, RFC 8439

- choice: authenticated encryption of the vault wrapping and of the sealed
  codes (contact, group, link).
- departure: the project uses XChaCha20-Poly1305 (a 24-byte nonce), not the
  12-byte nonce of RFC 8439. the extended nonce is not in the RFC. the
  reason is a random nonce for each message with no counter to keep.
  places: `crates/im-core/src/vault.rs` and
  `crates/im-core/src/group/{contact,link_code}.rs`.
- the HPKE reply above uses the plain ChaCha20-Poly1305 of RFC 9180.

## AES-GCM, NIST SP 800-38D

- choice: none of our own. AES-128-GCM is the AEAD of the MLS suite and is
  used inside OpenMLS only.
- place: the suite constant in `chat_crypto/mod.rs`. the project code calls
  no AES-GCM function itself.

## SHA-256, FIPS 180-4

- choice: a digest of log records, a pin of the server certificate, and a
  hash of tokens that the server keeps.
- places: the chain of records in `crates/im-core/src/client/chain.rs`; the
  certificate pin in `crates/im-net/src/tls.rs`; the checksum of server
  codes in `crates/im-core/src/server_code.rs`; the hash of tokens in
  `crates/im-server/src/lib.rs` (the server keeps the hash only, never the
  token).
- departure: none.

## Argon2id, RFC 9106

- choice: the key of the vault comes from the password of the person.
- place: `derive` in `crates/im-core/src/vault.rs`: Argon2id, version 0x13,
  memory 64 MiB (65536 KiB), 3 passes, 1 lane, 32-byte output.
- departure: the RFC names a memory of 2 GiB (first choice) or 64 MiB
  (second choice) with 3 passes and 4 lanes. the project takes the 64 MiB
  choice, but with 1 lane. the reason is not recorded: not checked. a
  password is limited to 1024 bytes.

## TLS and certificate pinning, RFC 8446

- choice: the channel to a server is TLS with a pinned certificate: the
  client knows the SHA-256 of the certificate of the server, so no
  certificate authority is trusted.
- place: `crates/im-net/src/tls.rs`. `PinnedCertificate` compares the hash
  of the end certificate with the pin and checks the handshake signatures
  with rustls. the provider is `ring`.
- version: TLS 1.3 only (RFC 8446). both configs use
  `with_protocol_versions` with `TLS13`, and the crates do not enable the
  `tls12` feature of rustls. there is no departure.
- note: the client never checks the name or the chain of the certificate;
  the pin replaces them.

## ECDSA P-256, FIPS 186-5

- choice: the gateway signs its list of token keys with its TLS key, so
  that a client can prove a split and a peer cannot forge a list.
- place: `sign_key_list` in `crates/im-server/src/access.rs` signs with the
  `ring` provider of rustls, scheme `ECDSA_NISTP256_SHA256`;
  `SignedKeyList::verify` in `crates/im-wire/src/keylist.rs` checks with
  `rustls-webpki` (`EndEntityCert::verify_signature`, `ECDSA_P256_SHA256`).
  the key is the P-256 key that `rcgen` makes for the TLS certificate.
- form: ECDSA over the curve P-256 with SHA-256 (FIPS 186-5), the signature
  in ASN.1 DER, the form of a TLS 1.3 `CertificateVerify` with
  `ecdsa_secp256r1_sha256`.
- note: the TLS key signs a second kind of message. the signed bytes start
  with the tag `im token key list v1` and a zero byte; a TLS 1.3 signature
  starts with 64 bytes of 0x20 and a context string, so a key list message
  is never a valid TLS signature input, and the reverse.
- departure: none.

## base64url, RFC 4648

- choice: binary values in JSON frames and in text codes.
- place: the engine `URL_SAFE_NO_PAD` in `crates/im-wire/src/lib.rs`,
  `crates/im-core/src/server_code.rs` and
  `crates/im-core/src/client/transfer.rs`.
- departure: no padding. the decoder rejects a non-canonical value (a test
  in `crates/im-wire/tests/frames.rs`).

## OPRF and VOPRF, RFC 9497

- status: the crate `crates/im-token` uses it, with the `voprf` crate
  `=0.5.0` (in sync with RFC 9497). the server does not use the tokens yet
  (gateways stage A, task 4: planned). this is the basis of the access
  tokens of the gateways.
- used: the VOPRF mode (a proof that the server used one key) with the
  suite `ristretto255-SHA512`. the crate is pinned with `=`.
- the issuer of a token is also its verifier. the server keeps a spent set
  for each token key, and a token is one use.
- not used: the POPRF mode and the other suites.

## Privacy Pass, RFC 9576 and RFC 9578

- status: planned, the same stage. the access tokens follow the idea of the
  privacy-preserving token: the issue is blind, so the use of a token
  cannot be linked to its issue.
- used: the blinded issue with the VOPRF of RFC 9497. which token type of
  RFC 9578 matches the final code is not checked.
- not used: no separate attester. the gateway checks a registration itself.
  no public verifiability (the token is not checked by a third party). the
  wire format of RFC 9577 is not used: the tokens travel in our frames. so
  the project follows the cryptography, not the whole protocol.

## links and references

- [threat model](threat-model.md)
- [protocol](protocol.md)
- [storage](storage.md)
- [gateways access design][access]
- [RFC 9420, MLS](https://www.rfc-editor.org/rfc/rfc9420)
- [RFC 9180, HPKE](https://www.rfc-editor.org/rfc/rfc9180)
- [RFC 8032, Ed25519](https://www.rfc-editor.org/rfc/rfc8032)
- [RFC 8439, ChaCha20-Poly1305](https://www.rfc-editor.org/rfc/rfc8439)
- [RFC 9106, Argon2](https://www.rfc-editor.org/rfc/rfc9106)
- [RFC 8446, TLS 1.3](https://www.rfc-editor.org/rfc/rfc8446)
- [RFC 4648, base64url](https://www.rfc-editor.org/rfc/rfc4648)
- [RFC 9497, OPRF](https://www.rfc-editor.org/rfc/rfc9497)
- [RFC 9576, Privacy Pass](https://www.rfc-editor.org/rfc/rfc9576)
- [RFC 9578, Privacy Pass issuance](https://www.rfc-editor.org/rfc/rfc9578)

[access]:
  superpowers/specs/2026-11-13-gateways-access-design.md
