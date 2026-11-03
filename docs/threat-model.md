# first-chat threat model

## status and scope

proposed support for the M0 design review. this is an analysis of threats
and required evidence, not proof that an implementation is secure.

the current goal covers design, the encrypted storage experiment, and a
direct chat through two terminal clients and a conventional server. group
authority is designed now; general group UI and fault campaigns are later
steps. no Tor anonymity claim is made for this goal.

use STRIDE to cover impersonation, tampering, disputed state, disclosure,
resource exhaustion, and permission escalation. the test names below are
required behaviors for the implementation plan, not existing tests.

## assets and trust boundaries

- private client identity keys, MLS secrets, and history belong only to
  the endpoint vault and unlocked client memory.
- server TLS keys, enrollment secrets, and queue rights belong to the
  separately unlocked server vault and service memory.
- an invitation gives limited setup access. its creation and use express
  consent, but do not prove the holder's real-world identity.
- the network, server operator, server ordering, and stored envelopes are
  untrusted. a server acceptance response is not a recipient receipt.
- UI text, pasted invitation data, wire frames, and database wrapper
  headers cross parsing boundaries and need bounds before expensive work.
- the OS, terminal, compiler, cryptographic libraries, and unlocked device
  are trusted within the stated deployment limits.
- an independent trusted channel is needed for manual key comparison.
  the unverified chat cannot supply its own independent trust anchor.

an honest service enforces queue capabilities for access control and
abuse limits. a malicious service can ignore these capabilities. endpoint
MLS and identity validation must still protect message confidentiality
and sender authenticity in that case.

## impersonation threats

### s1: replaced peer or signing key

- attack: the service presents a different key under a known name, or
  inserts a new credential into an existing conversation.
- control: pin identity-to-signing-key bindings, validate staged MLS
  credentials, compare a full verification value independently, and do
  not trust server assertions as identity updates.
- evidence: `reject_wrong_credential_binding` and
  `server_cannot_mark_peer_verified` must exercise the real core.
- evidence: `authenticated_key_change_blocks_old_chat` and
  `invalid_packet_cannot_replace_or_block_identity` must distinguish a
  valid replacement attempt from unauthenticated garbage.

### s2: invitation theft or first-use race

- attack: someone forwards or steals an unused invitation and uses it
  before the intended recipient.
- control: a contact code with a join secret and expiry, a join box that
  closes after the first valid request, and independent peer
  verification.
- limit: possession before first use can let a different person establish
  a contact. invitation possession alone must not produce verified status.
- evidence: `completed_invitation_rejects_second_identity`,
  `retry_setup_creates_one_chat`, and `setup_does_not_verify_peer`.

## tampering threats

### t1: changed frames or ciphertext

- attack: the service or network changes an envelope, Welcome, or setup
  field; a parser accepts trailing or unknown data outside its schema.
- control: TLS server validation, standard MLS validation, signed setup
  context, exact parsing, version checks, and size limits.
- evidence: `tampered_message_never_enters_history`,
  `changed_invitation_is_rejected`, and `bad_frame_is_bounded`.
- evidence must assert no accepted history, trusted identity change, or
  success receipt on failure. an ACK that discards invalid transport data
  is allowed only after a bounded rejection record is durable.

### t2: crash leaves MLS and history out of sync

- attack: process termination or a database failure occurs after some
  MLS writes but before history or outbox writes become durable.
- control: one real database transaction, no network side effects before
  commit, and discard mutated in-memory groups after rollback.
- evidence: `real_mls_application_rollback_is_atomic`,
  `crash_before_commit_restores_old_state`, and
  `crash_after_commit_restores_new_state` use child processes and reload.
- evidence: decrypt a real post-recovery MLS message and inspect actual
  application records. a synthetic MLS-like table is insufficient.

### t3: server replay, epoch gap, or fork

- attack: replay setup or messages, deliver future epochs before commits,
  or show different valid commits to different members.
- control: authenticated message IDs, durable deduplication, staged epoch
  checks, and the proposed creator-only commit policy. detect conflicts
  and stop the affected group rather than trust server order.
- evidence in the first chat: `replayed_setup_is_idempotent` and
  `replayed_message_is_displayed_once` across client restart.
- later group evidence: missing-commit catch-up and authenticated fork
  scenarios. do not claim those later scenarios passed in step three.

## disputed-state threats

### r1: false delivery or verification claim

- attack: an accepted queue write is shown as receipt by the peer, or a
  server response is shown as successful manual verification.
- control: distinct server-accepted, recipient-received, and verified-key
  states. only authenticated peer receipts and local comparison actions
  can set their respective states.
- evidence: `server_acceptance_is_not_recipient_receipt`,
  `receipt_is_bound_to_message_and_peer`, and
  `stale_verification_display_cannot_confirm_new_key`.
- limit: the product does not promise legal non-repudiation or an audit
  trail proving that a human read a message. do not add plaintext logs to
  satisfy that unrelated property.

## disclosure threats

### i1: database, journal, temporary file, or log disclosure

- attack: an offline reader finds message text, identities, credentials,
  or keys in an application file, crash report, or terminal recording.
- control: SQLCipher with no plaintext fallback, encrypted key wrappers,
  memory-only temporary stores, secret-free errors, protected file modes,
  encrypted backups, and disabled application plaintext exports.
- evidence: `wrong_password_does_not_open_profile`,
  `sqlcipher_required_before_schema_access`, and
  `profile_outputs_contain_no_plaintext_markers` while transactions and
  journals are active and after normal and abnormal termination.
- evidence must include all files under the tested profile and configured
  temporary directory, with public fixture markers chosen independently.
  marker absence supports only that tested file boundary.
- accepted exposure: a profile directory name is visible, because the
  program must find a profile before it can unlock it. the default name is
  `default`, and documents warn against a personal name. a value from `-p`
  also stays in shell history.
- accepted exposure: a log file is not encrypted, so that it stays readable
  when a profile does not open. it exists only after `--log-file`, has mode
  0600, and contains no user data. its hashes use a new key in each
  process. evidence: `log_has_no_user_data` and `disk_has_no_user_data`.
- text that starts as a slash command can hold an invitation code, so it
  is never stored as a draft. evidence: `slash_text_is_not_stored`.

### i2: unlocked memory reaches OS-managed storage

- attack: swap, dumps, hibernation, or terminal recording stores plaintext
  from an otherwise encrypted application.
- control: deployment requirements for protected volumes and swap,
  disabled dumps and recording, bounded secret lifetime, and memory
  locking with explicit failure handling.
- observed: the macOS host reported FileVault enabled and encrypted swap.
  this does not prove every OS or terminal persistence path is protected.
- completion must name the checked host properties and remaining limits.
  do not replace the owner's disk requirement with a database-only claim.

### i3: exposed metadata or forwarded plaintext

- accepted exposure: the server sees one network address for the logs of
  one client and can guess that they have one reader. members of a chat
  cannot see this. Tor will close it later. see ADR 0004.

- accepted exposure: `y` in the invitation panel gives the code to a system
  clipboard program from `PATH`, or to the terminal with OSC 52. the
  clipboard is outside this model. only this explicit key copies a code,
  and the code is one-time.

- attack: the service links queue accesses and MLS headers, or an
  authorized recipient shares content.
- control: keep titles, message text, return delivery credentials, and
  identity secrets out of service metadata. show the verification state.
- limit: standard MLS headers, queue linkage, sizes, timing, and network
  addresses are allowed only under the proposed design's stated scope.
  the metadata proposal still needs owner approval.
- limit: encryption cannot prevent an authorized member from disclosing
  plaintext they can read. no endpoint DRM or screenshot claim is made.
- evidence: `service_records_only_allowed_fields` inspects decoded wire
  requests and server records, not just encrypted database bytes.

## resource exhaustion threats

### d1: oversized input or password-wrapper parameters

- attack: a large frame, deeply nested encoding, message, invitation,
  or altered KDF header consumes unbounded memory or CPU.
- control: enforce frame, payload, text, decoding depth, KDF parameter,
  password, and concurrent-work limits before allocation or derivation.
- evidence: `reject_oversized_frame_before_body_read`,
  `reject_unbounded_wrapper_before_kdf`, and
  `full_queue_returns_bounded_error` test actual boundary behavior.

### d2: service censorship, dropped ACK, or unavailable creator

- attack: withhold messages, lose ACKs, fill queues, or keep the creator
  offline so commits cannot proceed.
- control: durable retry and deduplication, timeouts, quotas, visible
  failures, and explicit creator-offline behavior.
- limit: an untrusted service can refuse delivery. the PoC cannot promise
  eventual delivery against permanent censorship or expired retention.
- first-chat evidence: a basic restart and repeat-submission scenario.
  the larger disconnect and ACK-loss campaign remains step four.

## permission escalation threats

### e1: a writer reads or manages a log

- attack: a write token is used to read a log, to read join requests, or
  to close a join box.
- control: separate read, write, and manage tokens for each log, stored
  as hashes. the enrollment token creates logs but cannot read one.
- evidence: `wrong_tokens_are_unauthorized`,
  `fetch_joins_needs_the_manage_token_of_its_log`, and
  `tokens_are_stored_only_as_hashes`.

### e2: unauthorized group control

- attack: a member or service adds someone or commits a new epoch without
  the proposed creator authority.
- control: authenticate each membership operation and enforce the creator
  policy at every endpoint before merging staged state.
- evidence: retain a first-chat credential validation test. full group
  administration and conflicting-commit proofs belong to the group step.

## explicit limits and review points

the first-chat design still needs owner approval for sending before manual
verification, identity replacement handling, creator-only group control,
SQLCipher, and visible standard MLS header metadata.

password loss, device loss, safe backup restore, and full profile rollback
need a recovery policy before backup features ship. authenticated database
pages do not by themselves detect restoration of an older valid profile.
there is no trusted monotonic storage or complete backup-restore guarantee
in the current PoC. do not describe ordinary crash recovery as protection
against hostile rollback of a valid whole-profile snapshot.

compromised unlocked endpoints, malicious terminal hosts, and substituted
build tools are outside the protection of this design. list these limits
without claiming that ordinary transport or vault encryption fixes them.

## links and references

- [project](../PROJECT.md)
- [first-chat design][first-chat-design]
- [design evidence](evidence/01-design.md)
- [MLS specification](https://www.rfc-editor.org/rfc/rfc9420)
- [SQLCipher design](https://www.zetetic.net/sqlcipher/design/)
- [secure memory](https://doc.libsodium.org/memory_management)

[first-chat-design]:
  superpowers/specs/2026-10-30-first-chat-design.md
