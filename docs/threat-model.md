# first-chat threat model

## status and scope

proposed support for the M0 design review. this is an analysis of threats
and required evidence, not proof that an implementation is secure.

the current goal covers design, the encrypted storage experiment, direct
chats, and groups with roles through terminal clients and a conventional
server. fault campaigns are later steps.

Tor (see n1) hides network addresses: a server with an onion address does
not see the address of a client, and a client does not see the host of the
server. this is not anonymity on a server: the protocol links the logs of
one person on one server (one `watch` names them all, and one sync pass
reads them at one time), so the server can link them (i3, a4, n1).

use STRIDE to cover impersonation, tampering, disputed state, disclosure,
resource exhaustion, and permission escalation. the test names below are
required behaviors for the implementation plan, not existing tests.

## assets and trust boundaries

the iOS host adds a UIKit and Keychain boundary. it uses a protected,
backup-excluded sandbox path, a device-only biometric password entry, and a
native inactive-window cover. background lock interrupts network waits,
queues closure after draft writes, and hides old worker results. finite OS
background time can still delay closure until resume. this covers vault
closure and the inactive window. copies in GUI buffers, active screenshots,
and input extensions are outside that protection. UIKit also holds a memory
copy of the focused text for keyboard context; the input bridge clears it
when the keyboard is hidden or its secure-input view is replaced. there is
no APNs service in this implementation. optional local background checks
and their retained-memory trade-off are described below. see
[iOS client](ios.md) for implementation and verification limits.

- private client identity keys, MLS secrets, and history belong only to the
  endpoint vault and unlocked client memory.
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
- an independent trusted channel is needed for manual key comparison. the
  unverified chat cannot supply its own independent trust anchor.

an honest service enforces queue capabilities for access control and abuse
limits. a malicious service can ignore these capabilities. endpoint MLS and
identity validation must still protect message confidentiality and sender
authenticity in that case.

## impersonation threats

### s1: replaced peer or signing key

- attack: the service presents a different key under a known name, or
  inserts a new credential into an existing conversation.
- control: pin identity-to-signing-key bindings, validate staged MLS
  credentials, compare a full verification value independently, and do not
  trust server assertions as identity updates.
- evidence: `reject_wrong_credential_binding` and
  `server_cannot_mark_peer_verified` must exercise the real core.
- evidence: `authenticated_key_change_blocks_old_chat` and
  `invalid_packet_cannot_replace_or_block_identity` must distinguish a
  valid replacement attempt from unauthenticated garbage.

### s2: invitation theft or first-use race

- attack: someone forwards or steals an unused invitation and uses it
  before the intended recipient.
- control: a contact code with a join secret and expiry, a join box that
  closes after the first valid request, and independent peer verification.
- control: personal invitation output is bound to the requesting view and
  native form token. Back and lock discard its presentation. late worker
  success may update chat data but cannot show a code in another form or
  select a chat. the worker resolves the selected pinned server key again
  before it creates a right. native text is compact; QR/Copy/Share use the
  complete payload only after an explicit user action.
- control: a profile that started from a code alone holds no secret of the
  server and makes no log; each action that makes a log is refused on the
  client, so a code gives no free log. a link code or a voucher is not
  accepted as a start code.
- control: an answer in a join box is at most 92160 bytes. the records, the
  requests, and the answers of a log together stay under 64 MiB (and under
  the total limit of the server), also in closed boxes. a sweep removes a
  request 14 days after its post, and an answer 14 days after it was
  written. the sweep runs when a log is made. a request or an answer makes
  room by removing the oldest records of its log, as an append does. the
  joiner makes no log on the server, so a joiner gets no free log. only the
  holder of the read token that matches the posted hash reads an answer.
- control: the note of a join request is a claim of the joiner, not an
  identity. only the readers of the join box see it; it is gone after the
  decision, and it never goes into own names or the group state. the
  approver compares the request code (72 bits from the group ID and the
  signature key of the leaf) on another channel.
- control: a reject sends a sealed refusal through `Answer`. only a holder
  of the `manage` token can post it, and the key comes from the join
  secret, so the server cannot read it or forge one that a joiner accepts.
  limit: the server can tell a refusal from a welcome by its size and by
  the add commit that follows a welcome, so it learns the decision of the
  approver, not the person.
- control: when two devices of managers decide one request in two ways, the
  first answer in the slot wins. a welcome that finds a refusal there
  removes its person again, so no leaf stays in the group that nobody uses.
  limit: a manager with no `remove` right cannot remove it, and a
  `conflict` after a lost reply removes nobody.
- limit: possession before first use can let a different person establish a
  contact. invitation possession alone must not produce verified status.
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

- attack: process termination or a database failure occurs after some MLS
  writes but before history or outbox writes become durable.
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
- control: authenticated message IDs, durable deduplication, and staged
  epoch checks. the server keeps no epoch rule: each member takes the first
  valid commit of an epoch in log order and refuses a commit that breaks a
  rule. members keep a hash chain over the log and compare chain points in
  group texts, so a server that hides, adds, or changes a record for some
  members gives them "group history differs between members". a record that
  the server shows as deleted must be named by a deletion record, so the
  server cannot hide a record that way. the server can still refuse to
  deliver or delay; members see it but cannot force delivery.
- limits: a claim older than the last 1024 chain points is not checked, and
  a member with missed history cannot check claims at all.
- evidence in the first chat: `replayed_setup_is_idempotent` and
  `replayed_message_is_displayed_once` across client restart.
- later group evidence: missing-commit catch-up and authenticated fork
  scenarios. do not claim those later scenarios passed in step three.

## disputed-state threats

### r1: false delivery or verification claim

- attack: an accepted queue write is shown as receipt by the peer, or a
  server response is shown as successful manual verification.
- control: distinct server-accepted, recipient-received, and verified-key
  states. only authenticated peer receipts and local comparison actions can
  set their respective states.
- evidence: `server_acceptance_is_not_recipient_receipt`,
  `receipt_is_bound_to_message_and_peer`, and
  `stale_verification_display_cannot_confirm_new_key`.
- limit: the product does not promise legal non-repudiation or an audit
  trail proving that a human read a message. do not add plaintext logs to
  satisfy that unrelated property.

## disclosure threats

### backup file and recovery key

- attack: a person finds or steals a backup file, from a disk, a cloud, or
  a computer that got it from the share sheet.
- control: the file is sealed with a key from 32 random bytes, so there is
  no password to guess. a part cannot move in the file or to another file,
  and a cut file is refused.
- control: the client shows the 24 words one time and keeps neither the
  words nor the recovery key; no log or error has them, and no log has a
  root key, a token, or a voucher (`no_secret_goes_into_a_log`).
- control: the file holds no MLS state. the root keys, tokens, and server
  addresses are in it only as a copy that is sealed one more time, with a
  key from the words. a device that only writes files, and who knows the
  archive key, cannot open this copy.
- limit: who has the file and the words reads the whole history and has the
  root key and the log tokens of each chat. the words can be seen on the
  screen, in a picture of it, or in the text field of a restore.
- control: a member can replace the leaves of another person only by the
  leaf of a [return](protocol.md#return-of-a-person): the root of that
  person signed it for this group, with a number that is higher than each
  number in the present leaves. each member checks it, so a member cannot
  use a request two times, keep an old device in, or change something else
  in the same commit.
- control: a member keeps one request of each person and checks its
  signatures before it stores something, so nobody can fill the state. the
  tokens in the answer are sealed to the new leaf, and they change after
  the return, so the lost devices cannot write.
- limit: the request is a plain record. the server sees that a person of
  this chat comes back, and its root key in this chat.
- limit: a return needs no approval of a person: the line in the chat is
  the only sign. an old client or an old leaf in the chat holds the return
  for as long as it does not update.
- limit: a bad member can answer first with a group of its own that has the
  right ID and persons. the client asks again when 3 records that it must
  be able to open do not, also when the bad member writes between them. a
  member that writes such records on purpose makes an honest client ask
  again too, at most 3 times in 24 hours. a false group that claims a
  higher epoch than the real one is never found out: the person sees a
  quiet chat with the bad member.
- control: one bad member that makes a false group, also with a device
  change or a return in it, does not make this client change the tokens of
  the group, so the real members can still write. a new own device would
  not know that the group has no proof, so it gets the chat after the
  proof. a group that was found false goes to no device until the real
  answer and its proof. a direct chat has no such wait: its only other
  member made the welcome. the only manager of a group changes the tokens
  after the return only when a second member wrote that the archive knows.
- limit: the maker of a false group can take the person out of it. the chat
  then closes, and the client makes no new request, as an honest manager
  can have removed the person. the client still names the maker
  (`ChatView.unproved`), and the later copies of the keys keep the chat
  with the tokens of the last request, so another restore can ask again.
- limit: for a person with no manage token, in the chat and in the copy of
  the keys, this wait ends with no proof after 14 days. then the chat, also
  one of a false group, goes to the other own devices, and a leave goes
  into it. such a person can change no token.
- limit: so in a quiet group the lost devices keep the tokens until
  somebody writes. they show only ciphertext, and let the lost device write
  records that no member opens. a group in which only the maker of the
  welcome is left of the members in the archive keeps them until the person
  removes a member or a device.
- limit: the leaf of a person whose welcome was refused stays in the group
  until the proof too, as its removal changes the tokens.
- limit: a removal that the person asks for changes the tokens at once,
  also in a group with no such proof. in a false group it shuts the real
  members out.
- control: an old device that a return put out sends nothing in the chat
  and does not ask for a new return, so two devices do not fight for the
  place. a commit that it sends before it reads the return is of an epoch
  that is over, and each member skips it.
- limit: an old device that holds the manage token and started new tokens
  before the return can still send them before it reads the return. the
  others then need new tokens or an invitation.
- limit: there is no limit on the returns of one person. who has the root
  key and the write token can make a return about each 10 seconds; each one
  costs the members a commit, a line in the chat, and a token change, and
  takes the place of the leaf before it, also of the true person.
- limit: when the lost person was the only holder of the manage token, the
  lost devices keep the write token until that person changes it.
- control: of two restores of one file, only the last one that came back
  acts in a chat. the first one stops there and changes no token.
- limit: who has the root key of a chat (the file and the words, or an
  unlocked primary) can make a valid return. it can also sign the highest
  number, and then no later return of that person works in the chat.
- limit: an old device that a return put out goes on with its backups, and
  its newer files do not have the keys of these chats.
- limit: a removed own device knows the archive key and can open each file
  made before a new recovery key. the client offers a new key after the
  removal.
- limit: a deleted message stays in the files made before. the name, date,
  and size of a file tell that the person uses tnom and about how much they
  write.
- limit: an unlocked, compromised device holds the archive key.

### a thief and the return of a person

the [return](protocol.md#return-of-a-person) has no waiting time and no
approval by an old device: who has the file and the words is almost always
the owner. the price:

- attack: a thief has the file and the words. they become the person in
  each chat of the file at once, with the role of the person, and put the
  own devices of the person out. nothing in the system stops it.
- control: the members see the line that the person came back with a
  recovery key, and the own devices show that the profile was restored on
  another device. the verified mark stays, as the identity key is the same,
  so the mark does not warn. the person must tell the members in another
  way. a stolen root key needs a new identity: a second restore of the old
  file does not take the place back after the first change of the tokens,
  as the server refuses the old token. each return makes a manager change
  them. before that change a second restore only takes the place back until
  the thief does the same, and when the thief signed the highest number, no
  later return works in that chat.
- limit: for the same reason the file of a restore is used up after the
  return. until the person saves a new one, a second loss needs a new
  invitation. the client asks for the new file at each start, and it cannot
  force it.
- attack: a thief has the lost phone, unlocked. they can read and write as
  the person until the return. with the manage token of a chat they can
  also change its tokens, and then the server refuses the request of the
  file: the return does not happen, and the person needs a new invitation.
  after a return the phone is in no chat that came back; it stays in a chat
  that is newer than the file, and in a chat that waits.
- limit: such a phone was perhaps the primary, and then it has each root
  key. see the limits above for what a root key can do.
- limit: a new recovery key does not change the root keys. each old file
  stays a key to the identity for who has its words. the client says to
  destroy the old files and words after the first file with a new key, or
  to keep them when they can hold more chats. it cannot check either.
- control: the file alone gives its name, date, and size, and the words
  alone give nothing. the sealed copy of the keys also goes to the other
  own devices, inside the encrypted self group: the server holds this
  record as ciphertext that only the own devices open, so the words do not
  open it there. an own device that was removed can keep its copy, and with
  the words it opens it. the archive key, which each own device has, opens
  the history of a file and not the keys in it.
- limit: a bad member can answer with a false welcome of its own group. the
  records of the other members then do not open, and the client asks again.
  the bad member cannot act as the person in the real group. the limits of
  this check are above.
- limit: only a member with the write token brings a person back. a group
  in which all others only read gives no return, and the request waits with
  no end. a second writer before the loss helps.
- limit: a member that reads only, and an own device beside a newer one,
  name no old client. after a return they cannot read the chat and need a
  new invitation.

### i1: database, journal, temporary file, or log disclosure

- attack: an offline reader finds message text, identities, credentials, or
  keys in an application file, crash report, or terminal recording.
- control: SQLCipher with no plaintext fallback, encrypted key wrappers,
  memory-only temporary stores, secret-free errors, protected file modes,
  encrypted backups, and disabled application plaintext exports.
- control: the log of `tnomd` names a connection by a number of the process
  and a request by its kind and its outcome; it never writes the address of
  a client, a token, or a log ID
  (`the_console_shows_what_the_server_does`).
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
  process. evidence: `log_has_no_user_data`, `disk_has_no_user_data`, and
  `no_secret_goes_into_a_log` (the log at `trace` through a restore and a
  return).
- text that starts as a slash command can hold an invitation code, so it is
  never stored as a draft. evidence: `slash_text_is_not_stored`.

### i2: unlocked memory reaches OS-managed storage

- attack: swap, dumps, hibernation, or terminal recording stores plaintext
  from an otherwise encrypted application.
- control: deployment requirements for protected volumes and swap, disabled
  dumps and recording, bounded secret lifetime, and memory locking with
  explicit failure handling.
- observed: the macOS host reported FileVault enabled and encrypted swap.
  this does not prove every OS or terminal persistence path is protected.
- limit: SQLCipher locks its memory only up to `ulimit -l`; past it, the
  memory can go to swap. the failure is silent: the SQLCipher log is off,
  so that it does not draw over the terminal client. the CI tests on Linux
  pass this limit. the client does not warn of it yet (backlog).
- completion must name the checked host properties and remaining limits. do
  not replace the owner's disk requirement with a database-only claim.

### i3: exposed metadata or forwarded plaintext

- accepted exposure: the server sees one network address for the logs of
  one client and can guess that they have one reader. members of a chat
  cannot see this. the server does not need the address for it: one `watch`
  of a client names each log that the client reads on that server (each
  chat, each log that waits for a join, the self log), and one sync pass
  reads them at one time. a server with an onion address hides the address,
  not this link (see n1). see ADR 0004.

- accepted exposure: `y` in the invitation panel gives the code to a system
  clipboard program from `PATH`, or to the terminal with OSC 52. the
  clipboard is outside this model. only this explicit key copies a code,
  and the code is one-time.

- attack: the service links queue accesses and MLS headers, or an
  authorized recipient shares content.
- control: keep titles, message text, return delivery credentials, and
  identity secrets out of service metadata. show the verification state.
- limit: standard MLS headers, queue linkage, sizes, timing, and network
  addresses are allowed only under the proposed design's stated scope. the
  metadata proposal still needs owner approval.
- limit: encryption cannot prevent an authorized member from disclosing
  plaintext they can read. no endpoint DRM or screenshot claim is made.
- evidence: `service_records_only_allowed_fields` inspects decoded wire
  requests and server records, not just encrypted database bytes.

- accepted exposure: the own data of a person goes to each own device
  (stage 3b): the aliases of members, the chat names, the verified marks,
  and the read markers. it goes only inside `data` records of the self
  group, end-to-end encrypted to the own leaves; no other member and no
  server reads it. before stage 3b an alias never left its device.
- accepted exposure: the server sees the size and the time of each self
  record. a read marker goes after 3 seconds with no new read in the chat,
  or at a change of the main chat, or at quit, so the server learns that
  the person used the client at about that time. the server already sees
  the time of each sent text and each sync, so the new leak is small. one
  record goes for many reads, not one for each.
- limit: a stolen linked device that is not removed yet gets the own data
  too. it reads the chats anyway, so the risk does not grow.
- control: a received verified mark does not make a key trusted. it applies
  only when its keys are the keys that this device sees: the root of the
  chat and the current peer with no candidate key. else the device drops
  it, and the person compares again. a check of a group member names the
  member ID, which is the key itself, so it cannot fit another key; a check
  of a member that this device has not seen yet is kept for the add.
- evidence: `a_verify_reaches_the_other_device`,
  `a_mark_for_other_keys_is_dropped`, and
  `a_check_of_a_member_not_seen_yet_is_kept`.

### iOS retained background session

- attack: a person or process with access to a locked phone reads retained
  keys or weaker-protected files, or opens the returning chat screen.
- accepted trade-off (owner, 2026-12-05): optional local background checks
  keep the vault and decrypted GUI data in memory. encrypted files and
  non-secret settings remain accessible to the app after the device's first
  unlock. device authentication protects the returning interface; it does
  not remove keys from memory or provide a cryptographic vault lock.
  Disable restores complete OS file protection and close-on-background.
- controls: default off, explicit disclosure before enabling, no new key
  persistence, screen cover, cancellable authentication with stale-result
  rejection, and no read acknowledgements behind the cover. failed or
  cancelled authentication does not reveal content. Close profile returns
  to the normal cryptographic unlock flow.
- metadata: local alerts say only "New messages", with no userInfo, chat,
  sender, or message identifiers. the icon badge exposes the unread count
  to iOS and anyone who can see the icon. APNs is deliberately not used:
  there is no remote push service, push-token registration, or remote push
  payload in this path. this avoids adding that service and push-delivery
  metadata to the messaging threat model. the own server still observes the
  check's source address and timing. existing trust in iOS for local
  display and the retained-memory trade-off remain.
- evidence:
  [native controller tests](../apps/ios/tests/background/BackgroundTests.m),
  [session tests](../crates/im-app/src/session.rs), and
  [notice policy tests](../crates/im-gui/src/model/background.rs). the
  owner confirmed one real background notification and badge update on a
  locked iPhone with `b78b3a3` on 2026-12-05, without reopening the app,
  after about five minutes of waiting. this does not prove a fixed
  interval, repeated delivery, persistence after restart, or battery
  impact.

### native iOS message previews

- surface: UIKit temporarily holds a display-text copy and a visual source
  preview for a message context menu. these are decrypted UI data in
  memory; they do not add files, logs, preferences, or network traffic.
- controls: background and protected-data callbacks dismiss the native menu
  and hide retained preview views. the existing poll rejects stale chat or
  message selections. Rust rechecks deletion permission before opening its
  existing confirmation. Copy writes to the clipboard only after the user
  selects Copy, as in the existing message menu.
- limit: this does not protect an already unlocked screen from the OS or
  from a person who can see it. physical-device privacy checks remain
  separate from native fixture tests.

### i4: planned push relay metadata

owner decision on 2026-11-30: the planned notification path is message
server -> separate relay -> APNs -> device. the relay has a different
public IP. the [iOS boundary](ios.md#planned-push-notification-boundary)
defines the selected architecture. no push implementation is present yet.

- attack: a push provider learns the message server's location, or
  correlates device activity with message traffic.
- control: only the relay connects to APNs. do not include the message
  server's address, hostname, endpoint, or links in APNs requests. block
  direct APNs egress from the message server, including retry/fallback
  paths. send only a fixed generic alert plus required routing and
  authentication fields; no chat content or chat/message identifiers.
- accepted exposure when enabled: Apple sees the relay's source IP, device
  token, application topic, provider identity, payload, and timing. the
  relay sees its delivery routing and timing; a direct connection also
  exposes the message server address to it. compromised relay routing can
  link signals to devices, forge alerts, or suppress alerts.
- limit: a relay prevents direct server-address disclosure through the
  selected push path. it does not prove anonymity or prevent timing
  correlation, shared-infrastructure linkage, or discovery by other means.
  the relay must not have message-read credentials or identity keys.
- control: explicit opt-in after a metadata explanation; off by default.
  off means no permission request, token registration, push connection, or
  retry activity. disablement must stop new work and remove earlier relay
  registrations, with offline cleanup specified before implementation.
  account for pushes already accepted by APNs; do not promise recall.
- evidence required: disabled startup/restart with zero provider activity;
  a payload/routing inspection; direct-egress and fallback checks; relay
  failure with normal message sync; token rotation, disablement, and late
  response tests. no such implementation evidence exists yet.

## resource exhaustion threats

### d1: oversized input or password-wrapper parameters

- attack: a large frame, deeply nested encoding, message, invitation, or
  altered KDF header consumes unbounded memory or CPU.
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
- control: a profile with several gateways skips a gateway that is down (a
  network error or `Unavailable`) for the rest of a sync pass, so one dead
  or hostile gateway does not stop the chats on the others. the snapshot
  shows the problem of each gateway.
- control: the enrollment secret of a gateway goes only to that gateway; a
  code of another gateway never gets it.
- control: a chat on a gateway other than the first goes to a linked device
  through the self group on the first gateway. the offer holds the log
  tokens and the pin and endpoint of the gateway, sealed end-to-end among
  the own devices. the first gateway sees ciphertext and gets no request
  for the log. a gateway that a device does not know is added by its pin.
- control: the registration secret and the enrollment secret of a gateway
  go to a linked device only inside the sealed link reply, and later inside
  a `gateway` record of the self group. a chat token never goes to another
  device: each device issues its own stock. a device never replaces a
  registration that it holds.
- limit: an untrusted service can refuse delivery. the client cannot
  promise eventual delivery against permanent censorship or expired
  retention.
- first-chat evidence: a basic restart and repeat-submission scenario. the
  larger disconnect and ACK-loss campaign remains step four.

### d3: a writer fills the log

- attack: a member with send appends at the rate limit, or a removed
  manager uses the old manage token before the rotation.
- control: each log takes at most 300 appends and 16 MiB in each minute. a
  removal rotates the tokens first, so a flood cannot block it, and the old
  manage token stops at the rotation.
- limit: a writer can fill the log at the rate limit until a manager
  removes it, and the oldest records go first. a person cannot be blocked
  for all time: a manager can always rotate and remove.

### i4: the history of a person on the way to a new own device

- attack: the server reads the moved history, or swaps or reorders its
  parts; a stolen linked device takes the history.
- control: the parts are sealed with XChaCha20-Poly1305 under a random key
  of 32 bytes for each transfer. the key and the read token go only in the
  sealed self event `history`. the self group seals it to each own leaf, so
  each own device can read the key; `to` names the device that takes it.
  the part number is in the associated data, so a part cannot stand for
  another; a gap or a part that does not open ends the transfer. the device
  gets no write token of the transfer log, and it deletes the log at the
  end.
- limit: the server sees the size and the time of the transfer, so it
  learns about how much history the person has. the server can hold back
  parts: the moved line then says "coming" until the log goes after 7 days,
  and then shows the failed line, and the person can ask again. a stolen
  linked device that is not removed yet gets the whole history; the link
  needs the 6-digit compare, so the risk grows little.
- evidence: `the_server_sees_no_text`,
  `a_part_does_not_open_with_another_number_or_key`,
  `a_part_that_comes_twice_is_applied_once`.

### i5: saved messages

- attack: the server reads the notes of the person to self.
- control: a note goes only in the sealed self event `note`, to the own
  leaves of the self group; the server keeps its ciphertext in the self log
  for at most 14 days, and each device keeps the note in its encrypted
  vault. a note that the person deletes before it went never leaves the
  device.
- limit: the server sees the size and the time of each note, also on a
  profile with one device. a deleted note that went stays as ciphertext in
  the self log until the log drops it.
- evidence: `a_note_shows_on_the_other_device`,
  `a_note_deleted_before_it_went_never_leaves`.

### d5: connections that wait

- attack: a client opens many connections, or many `watch` requests that
  wait, to use up the server.
- control: a connection is a task, not a thread; at most
  `--max-connections` (default 10000) at one time; a connection with no
  frame, or that does not read a reply, closes after `--idle-timeout`
  (default 120 s); a failed accept (no file handle) pauses 100 ms; a
  `watch` waits at most 60 s and holds no lock; a byte during the wait ends
  the connection.
- limit: the server learns that a client is online while its `watch` waits,
  and that its logs belong to one client, as it learns from the one
  connection of a sync pass (ADR 0004).
- evidence: `the_connection_limit_refuses_the_next`,
  `an_idle_connection_closes_at_the_idle_timeout`,
  `five_hundred_waiting_watches_run_no_request`.

### i6: the tree of a large group on the server

- attack: the server reads the tree of a group (the credential of each
  device tells who is in it), or gives the joiner another tree.
- control: the tree is sealed with XChaCha20-Poly1305 under a random key of
  32 bytes for each upload. the key and the read token go in the welcome
  record, sealed with the join secret of the invitation (a welcome to an
  answer slot) or inside the self group (a welcome to an own device), so
  the server, which sees the answer slot, cannot read them. the part number
  and the part count are in the associated data. the joiner checks the
  SHA-256 of the parts from the welcome, and MLS checks the tree against
  the tree hash of the signed group info, so a changed or swapped tree
  fails.
- limit: the server sees a transfer log of a size at the time of an add, so
  it learns about how large the group is. it can hold back the parts; the
  join then ends with `Problem::GroupTreeMissing`, and the person asks for
  a new invitation.
- evidence: `a_changed_part_is_refused`, `a_changed_tree_is_refused`,
  `a_missing_tree_ends_the_join_with_a_problem`,
  `a_tree_reference_opens_only_with_the_join_secret`.

### s3: a lost or stolen own device

- attack: a device of a person is lost or stolen; whoever holds it reads
  the chats and appends to their logs.
- control: any other own device removes it after the profile password
  (`remove_device`): it leaves the self group and, at once and with no wait
  for any device, each chat (each leaf of the own root that no staying
  device named); the person that removes holds the manage token of a group:
  its removal commit rotates the write and manage tokens of the group,
  saved with the commit; in a direct chat the holder of the manage token
  rotates and sends the new tokens, sealed, to the leaves that stay; the
  owner of a group where the remover has no manage token rotates later; the
  remover rotates the write and manage tokens of the self log (the read
  token stays) and gives the new ones to the staying devices inside the
  self group. a device that a removal took from a chat by mistake marks it
  lost and the primary brings it back; a primary that loses a chat this way
  leaves it and asks for a new add. the removed device holds no key of a
  later epoch, so it reads no new message, and its appends to a group or to
  a direct chat are refused. the self group check refuses a commit that
  changes the name or the date of a staying device. the password keeps a
  thief with an unlocked device from removing the other devices.
- limit: the removed device keeps what it read before; it keeps its own
  server registration, which the server cannot tell from others (anonymous
  tokens). a thief who knows the password can remove the owner's devices;
  each own device holds the manage token of the self log, so a stolen
  device can rotate it first and lock the other devices out of the self
  log: the person then needs a new self log (backlog); the race of two
  rotations ends with one winner, and the other commit is dropped; a
  removal by a device with no manage token does no rotation, so the removed
  device keeps the self log write token, and the manage token if it had one
  (a stolen primary of before the self log token change); a removed device
  of a member that has write but no manage token in a group keeps the write
  token until an owner device rotates; a removed device that holds the
  manage token of a direct chat or group can rotate first (as for the self
  log); a direct chat rotates only when a device of its creator is online
  after the removal, so until then the removed device keeps write; a direct
  chat in which the creator or the peer runs a client with no
  `direct-access-v1` never rotates, so the removed device keeps the write
  token of that chat; an older own device of the creator loses write in a
  direct chat until the next rotation (nothing sends a missed
  `direct_access` record again, and its cursor has moved past it); the caps
  of a chat are kept per person and the last caps record of a person wins,
  so with own devices on mixed builds an updated device can name
  `direct-access-v1` for the person, and then an older device of that
  person (on either side) loses write when it rotates; in the same way a
  group reader or an older device of a person with no `return-v1` stops
  reading a chat at a device link of version 2; a message sent in a chat
  between the loss and the return of a device is not readable by it; a
  removed primary leaves the new primary with no roots until the person
  types the words of the recovery key there (`take_roots`). then this
  device holds the roots and the key that opens the copy, as each primary.
  the chats that only the copy has stay in its later copies. a chat that
  the person left before the loss can be among them: a return into it is
  refused, as the person is no member. a chat that the person deleted only
  on this device (`delete_here`) can be among them too. a return into it is
  not refused, as the person is still a member there, so a later restore
  can bring such a chat back. with no words, a new recovery key needs a
  consent to the loss, as it drops the only copy of the old roots.
- evidence: `the_removed_device_leaves_each_chat`,
  `a_removed_device_cannot_append`,
  `a_peer_manager_rotates_after_a_device_removal`,
  `a_wrong_password_removes_nothing`,
  `a_removal_rotates_the_self_log_tokens`,
  `a_manager_removal_rotates_the_group_at_once`,
  `a_removal_in_a_direct_chat_rotates_its_tokens`,
  `a_peer_without_the_direct_access_cap_gets_no_rotation`,
  `the_rekey_of_an_adopt_keeps_the_direct_tokens`,
  `an_add_that_renames_a_staying_device_is_refused`,
  `a_remover_keeps_its_tokens_over_an_older_tokens_record`,
  `a_lost_device_gets_the_group_back_with_its_history`.

### d4: a transfer log fills the server

- attack: a person with access makes transfer logs, which drop nothing, to
  fill the disk of the server.
- control: a transfer log costs a chat token, as each new log. it holds at
  most `--transfer-log-bytes` (default 2 GiB), takes at most
  `--transfer-rate` (default 64 MiB) in each minute, and goes 7 days after
  its creation, checked at each request. each record counts 1 KiB more than
  its size, so a flood of empty records meets the same limits. a transfer
  log takes no join box, so nothing drops its records. all records of the
  server count in `--total-bytes` (default 8 GiB); over it, each append
  gets `Quota`.
- control: all transfer logs together hold at most `--transfer-total-bytes`
  (default 4 GiB), which must be less than `--total-bytes`; so a flood of
  transfer logs cannot fill the room of the chat logs, and the chats go on.
- limit: a flood of transfer logs can fill the room of transfers for 7
  days, so a real transfer waits. the server sees the size and the time of
  a transfer log (for example, the size of the history of a person), and
  holds its ciphertext for up to 7 days; it reads no content.
- evidence: `a_full_transfer_log_refuses_and_keeps_its_records`,
  `a_full_server_refuses_a_transfer_append`,
  `a_transfer_log_goes_after_seven_days`.

## permission escalation threats

### e1: a writer reads or manages a log

- attack: a write token is used to read a log, to read join requests, or to
  close a join box.
- control: separate read, write, and manage tokens for each log, stored as
  hashes. the enrollment token creates logs but cannot read one.
- evidence: `wrong_tokens_are_unauthorized`,
  `fetch_joins_needs_the_manage_token_of_its_log`, and
  `tokens_are_stored_only_as_hashes`.

### e2: unauthorized group control

- attack: a modified client adds someone, changes a role, removes the
  owner, or sends text without the right.
- control: each honest client checks each commit with the rules of the
  protocol before it merges it, and shows a text only from a member with
  send. the check reads no clock, so members do not split on it. rights
  depend on honest clients: the server checks only tokens.
- evidence: `a_commit_that_breaks_a_rule_is_not_merged`,
  `a_reader_text_is_not_shown`, and the table tests in `group_rules.rs`.

### e3: a reader or a removed member appends

- attack: a reader or a removed member writes to the group log.
- control: a group state holds no write token. a member gets the write
  token only in an access record, which an honest client accepts only from
  a manager and only for its own rights. when a member loses a token, the
  write and manage tokens change before the commit.
- limit: the read token stays, so a removed member can still fetch the
  ciphertext and sizes of new records, but it cannot decrypt them.
- evidence: `a_reader_has_no_write_token` and
  `a_removed_member_is_locked_out`.

## access threats

these threats come with the access control of gateways (stage A of the
gateways design). the gateway is a server that issues one-use tokens to
registered people.

### a1: a leaked invitation or voucher

- attack: an access invitation or an operator voucher is copied, posted in
  public, or sold. whoever redeems it first gets a registration.
- control: the right is one use, and the gateway refuses a second redeem
  with `Code::Conflict`. an invited registration waits 7 days before it can
  invite, and the invitation budget refills slowly.
- limit: a leak before the first redeem gives the registration to the wrong
  person. the inviter cannot take it back after the redeem.
- control: a code in a message asks first. the composer reads each word
  that starts with `tnom:`, `imv1:`, or `ims1:`, also inside a sentence or
  after a quote, a bracket, or a colon, by its magic. a personal
  invitation, a voucher, or a server code shows "This code gives access to
  your server. Anyone in CHAT can use it first. Send it?" (a server code
  `ims1:` works more than once, so the text does not say "once") and goes
  only at a second send of the same text. a device link code never goes
  into a chat, and a one-line command never carries a code into a chat. in
  the GUI, only the Send button of the sheet sends; Enter in the field
  under it does nothing.
- limit: the warning is a setting of the profile (`/set code-warning off`,
  default on). with it off, and after a confirm, each member of the chat
  can redeem the right first.
- control: the code envelope. since stage D each `tnom:` code is sealed in
  an envelope with a random salt and a fixed size from four (see the
  [protocol](protocol.md#code-envelope)). it hides the kind: the text has
  no readable magic, and the size does not tell a direct code from a group
  code, a link code, or a voucher. a filter or a person who sees a pasted
  text cannot see at once that it is a voucher.
- limit: the envelope is no secret. the key comes from the salt that is in
  the text, so anybody who has the text opens it. a person or a program
  that holds a code holds what it gives. the size shows the length class of
  the body only. a plain code of the older form keeps its visible magic; it
  is read as "older version" and never decoded. the composer warning above
  reads the magic after the envelope is opened, and it also stops a word of
  64 or more base64url characters after `tnom:` that does not open, because
  a damaged or cut code can be a secret.
- the life of an invitation right: `make_right` stores the hash of the
  right with an end (at most 30 days; 24 hours for a personal code, 7 days
  for a grant in a chat). a `redeem` after the end gets `expired` until the
  gateway deletes it, then `unauthorized`. the gateway deletes an unspent
  right past its end when a log is made. the hash and the end stay in the
  database until then; a spent right stays as a spent row.
- the lost budget: a right that nobody redeems before its end is lost, and
  the invite token that made it is spent. the balance does not come back,
  because a refund would link the token to the right. `balance` shows the
  budget, and the refill goes on with the clock.
- the pending secret: the client saves the secret of a `redeem` before the
  request, so a lost reply does not lose the voucher. it is at rest in the
  encrypted vault, as the registration secret is, and has the same
  protection: whoever reads the vault can use the registration. it is on
  one device and never in a grant, a link reply, or a log.

### a2: a hostile registrant

- attack: a person with a registration spends chat tokens for junk logs, or
  invites many accomplices.
- control: the budgets bound the live logs (1000) and the invitations
  (start 3, refill 1 each 7 days, maximum 20). the ceiling of new
  registrations for each day (200) bounds the growth. a refusal gives
  `Code::Quota` and a counter in the statistics, with no data about a
  person.
- limit: a determined person with a few registrations can still use their
  budgets. the operator can turn the token key at once with
  `tnomd --rotate-token-keys`.

### a3: a hostile operator splits the token key

- attack: the operator gives one person a token key of its own, so the
  tokens of that person are the only ones that use this key. the use of a
  token then links to its person.
- control: the key consistency check of stage B. the gateway signs the list
  of its token keys with its TLS key, with a counter, and the pin is
  SHA-256 of the certificate in the list. a client takes a key only from
  such a list. a client with a registration on a gateway sends its held
  list in each ready chat on that gateway (`App::Keys`), once for each
  counter. a receiver with a registration there compares it with its own
  list: two lists with good signatures, one counter, and other keys prove
  that the gateway shows different keys to different people. a lower
  counter than a list that the client held or was told is the same proof.
  the client then stops spending tokens on that gateway only (`pay` gives
  `NoAccess`; refill and exchange stop; reads, sends, and other gateways go
  on), shows `GatewayProblem::KeySplit`, and keeps both lists. the halt
  names the chat of the peer when a list that a peer told found the split;
  when the list of the gateway found it against a held list or a held told
  list, it names no chat. a list of a peer with a bad signature or another
  pin is ignored, and a list that the gateway did not sign changes nothing:
  a peer cannot stop a gateway or change a held list with a lie. a list
  that the gateway shows with a bad signature, or with a public key that
  does not hash to its ID, halts it with `BadKey`. a halted gateway ignores
  a told list. on the path of a voucher the check runs on a copy of the
  gateway entry (a new one, or the entry of an enrolled profile that
  redeems), so a bad list gives `Problem::Invalid`, no halt, and the found
  split is not kept. a person lifts a halt with `Client::resume_gateway`.
- limit: a person with no peer on the gateway cannot compare.
- limit: a `keys` record tells each peer of a chat that the sender has a
  registration on that gateway (not only an enrollment), and the time of
  each refresh, which is a change of the counter.
- limit: an operator that makes a new list (a higher counter) for each
  person in turn keeps two persons on different keys. it shows as key
  changes with no turnover, and the client does not find it.
- limit: a gateway that comes back from a backup shows a counter that went
  down, which looks like a split. the person resumes the gateway.

### a4: links by one TLS connection

- attack: the operator sees that the requests of different chats of a
  person come on one TLS connection or from one address, and so links the
  chats. the blind tokens do not hide the network path.
- control: stage B has none. a refill sends `issue` and the next
  `create_log` on one TLS connection, one after the other, so an operator
  that logs connections links the registration of a refill to the next new
  log. this holds for each refill under ten tokens.
- control (invitations): `make_right` sends `MakeRight` on a new connection
  that carries no other request, and the `issue` of an `invite` token is on
  a connection of its own too. so an operator cannot link the `right_hash`
  to the registration by a connection, even when the person read the
  balance just before. the later `redeem` of the invitee comes from another
  person on another connection. the address still links them: see the limit
  below.
- limit: open. Tor to an onion server hides the address but does not close
  this, and a Tor circuit for each request would not close it either: the
  `watch` and the sync pass already link the logs of a person (i3), and the
  timing links a spend to a refill. a separate connection for `issue`,
  `redeem`, and `exchange`, and a refill that does not run just before a
  spend, help only with a change of the watch and the pass: see
  [backlog](backlog.md), "logs of one person that a server cannot link".

### a5: the turnover of the token key

- attack: a token of an old key is used after the key has gone, or a
  turnover makes valid tokens fail, or a turnover is used to find who holds
  tokens of a given period.
- control: the key turns each period (30 days). old tokens stay valid for
  one more period, then the gateway refuses them with `Code::Expired`. a
  spent token is kept in a spent set for each key.
- limit: the turnover time can link a token to a period of its issue. an
  emergency turn (`tnomd --rotate-token-keys`) makes unspent tokens invalid
  at once, and the people have to ask for new ones.
- limit: a seized database shows three small facts. an invited registration
  shows by `invite_refill_at` equal to `created_at` plus the delay. an
  exchange shows the stock size of one holder. the WAL can pair the right
  update of a recent redeem with its registration insert until a
  checkpoint.

### a6: an ask for access inside a chat

- attack: another member of the chat reads the grant of an ask and redeems
  the right before the asker, or sends a forged grant, refuse, or cancel
  for an ask of another person.
- control: the grant is sealed with HPKE to the one-time key of the ask
  (info `im-access-grant-v1`), bound to the leaf of the asking device as
  aad. the private key lives only on that device and is in no transfer,
  welcome, or chat offer, so no other member and no other own device can
  open the grant. a grant or a refuse counts only from the asked person and
  to the asker, a cancel only from the asker, and a record for an ask that
  this device did not make or keep is skipped. the asker checks that the
  right names the gateway of the ask before the redeem.
- attack: the asked member grants a right with the right pin and an
  endpoint that never answers, to stop the asker's client.
- control: the redeem runs after the outbox in each sync, so it stops no
  record. the grant is tried again only after a network failure, and only
  until the end of the right, at most 14 days after the ask; then it goes.
- control: one ask gets at most one counted answer: the first grant or
  refuse in the log ends it on each device. a device of the asked person
  drops its own answer that did not go out when it sees the answer of
  another own device. the right of a grant is saved with the grant before
  `make_right`, so a restart neither loses the right nor sends two grants.
- limit: two devices of the asked person that answer before they read each
  other both send a grant; the second right is lost, with its budget.
- control: a grant with no invitation left is refused before anything is
  saved; a grant whose `make_right` fails for good leaves the outbox, and
  only the grant, not its chat, waits after a network failure.
- limit (time link): the gateway sees `make_right` of the asked person and,
  soon after, the `redeem` of the asker. both go on connections of their
  own (a4): `redeem_right` (and `redeem` of a voucher in an open profile)
  sends the `Redeem`, and the `Issue` probe of a retry, each on a new
  connection (`Mailboxes::apart`) that carries no other request, so the
  shared connection of the asker's chat traffic never carries the secret of
  the new registration. the first start by a voucher keeps the shared
  connection: no chat traffic exists on it yet. the time between the two
  requests can still link an ask to the registration that follows, as for
  any invitation. the right does not name the chat.
- limit: an ask and its answers are records in the log of the chat; the
  gateway sees their size and time, not their kind.

### n1: network addresses and Tor

new chats require an explicit server choice when several servers permit
creation. gateway IDs, not display names, carry this choice through the
worker. failure, missing access, or removal of the selected server does not
authorize a fallback. this changes no pin, anonymity, or isolation rule:
the chosen endpoint still decides the direct or onion path.


- attack: a censor blocks the address of a server, or finds its host and
  takes it down; a server or a network observer learns the network address
  of each client.
- control: a server with an onion address (`NAME.onion:PORT`) is a Tor v3
  onion service: the codes hold only the onion address, so neither the
  clients nor a censor learn its host, and the server sees no client
  address. `tnomd` has no Tor code; a standard `tor` publishes it, and in
  `deploy/tor` `tnomd` has no route out of its internal network.
- control: the address decides the path, with no setting. an onion host
  goes only to the Tor of the client; the direct dialer and the resolver
  refuse it before any lookup, so it never reaches DNS or a direct
  connection. while Tor is not ready, the server shows "waiting for Tor"
  and nothing falls back. the TLS pin of the server still proves the
  server; Tor adds the hidden path.
- control: `tnomd` refuses an onion public endpoint with a direct objects
  endpoint: the objects endpoint would give away the host.
- control: each server is its own Tor isolation group: two servers do not
  share a circuit, so they cannot link a person by it.
- limit: Tor does not hide from a server which logs one person reads. the
  main link is the protocol: one `watch` names each log of the person on
  that server, and one sync pass reads them at one time (i3). the Tor
  circuit adds a second link: each connection of a profile to `host:port`
  uses one circuit while it is open, and an operator that controls the
  `tor` of the server (its logs, or `HiddenServiceExportCircuitID`) sees
  which streams share a circuit. a Tor isolation for each request alone
  does not help while the watch and the pass link the logs. see
  [backlog](backlog.md), "logs of one person that a server cannot link".
- control: the Arti of the client uses vanguards-lite (the `vanguards`
  feature of `arti-client`): an onion circuit goes through a small set of
  second-hop relays that changes slowly, so a hostile onion server that
  makes a client build many circuits to it does not find the guard of the
  client fast (guard discovery). with no such feature Arti keeps the mode
  disabled. evidence: `an_onion_client_uses_vanguards`.
- limit: the server can be replaced only with its keys. the onion address
  is the hash of the key of the onion service, and the client checks the
  TLS pin of the server too. both keys are on the host of the server, so a
  person who takes the host can act as the server; the MLS of the chats
  still hides the text. a code that is changed on its way to a person (an
  onion address and pin of another server) sends the person to that server;
  Tor cannot find this, and the channel that carries the code must be safe.
- control: with no bridge, a Tor that makes no progress for 20 s goes to
  Snowflake by itself, so a person in a censored network needs no setting.
  the cost: a short failure of the network moves a profile to Snowflake,
  which is slower; `/tor no-snowflake` moves it back.
- control: bridges (Snowflake, obfs4, webtunnel) reach Tor where the
  network blocks it. the choice of the person is a record of the encrypted
  profile.
- accepted exposure: the Tor state of a profile (`<profile>.tor/`: the
  guards and the directory cache) is not encrypted. it shows that the
  profile uses Tor and which guards it has. Arti caches the bridges in use
  there, so a person with the disk reads each own bridge line (address and
  `cert=`), also after `/tor no-bridges`; a private bridge is as safe as
  the disk. see [backlog](backlog.md), "Tor state on disk".
- accepted exposure: a bridge sees the network address of the client, and
  the network sees a connection to the bridge (Snowflake: to the broker
  through a front domain, then WebRTC to a volunteer).
- accepted exposure: a server with a direct address sees the network
  address of each client: Tor to a direct server is not in 0.1.
- limit: timing and sizes still pass through Tor; a server and a global
  observer can try to match them. the watch connection, read markers, and
  send times show when the person uses the client. a server together with
  the client's guard or bridge can match this to the network address. the
  iOS development client embeds Arti and IPtProxy; iOS remains outside the
  0.1 release scope. native bridge listeners are loopback-only and stop
  with their lease, but an upstream transport dial can finish after stop.
  IPtProxy state inherits iOS file protection and is excluded from backup;
  transport logging is disabled. its upstream binary adds a pinned SwiftPM
  supply-chain dependency.
- limit: a profile with an onion server and a direct server shows its
  address to the direct server. the two servers can link the person only if
  they share data, for example by the timing of messages in one chat.
- evidence: `the_direct_dial_refuses_an_onion_host_before_a_lookup`,
  `an_onion_endpoint_with_no_dialer_is_not_ready`,
  `an_onion_server_with_tor_not_ready_waits_for_tor`,
  `an_onion_server_with_a_direct_objects_endpoint_is_refused`,
  `an_onion_client_uses_vanguards`, and the live tests of
  `crates/im-tor/tests/live.rs`.

## explicit limits and review points

the first-chat design still needs owner approval for sending before manual
verification, identity replacement handling, SQLCipher, and visible
standard MLS header metadata. group rights depend on honest clients, and an
access record uses the member signature key for X25519 as well.

password loss and full profile rollback have no complete policy yet.
authenticated database pages do not by themselves detect restoration of an
older valid profile. there is no trusted monotonic storage in the current
version. do not describe ordinary crash recovery as protection against
hostile rollback of a valid whole-profile snapshot.

a development build of `tnom-gui` that `cargo run` starts runs from an app
bundle (`target/debug/Trust No One.app`, bundle id `org.tnom.gui`) that is
signed with a local self-signed certificate (`scripts/sign-gui.sh`), so
that the Keychain keeps "Always Allow" across builds. the private key of
that certificate is in the login keychain, and `codesign` may use it with
no prompt. a program of the same user can thus sign another binary as
`tnom-gui` and pass the Keychain access rule of the saved password with no
prompt. this is a trade-off of a developer machine; a release build needs a
real signing identity, and `TNOM_NO_SIGN=1` turns the local signature off.

the profile directory holds one plain text file, `gui.json`, with the
window place and two switches of `tnom-gui`. it holds no chat ID or name,
so a person who reads the files sees how the window was, not with whom. the
file names, sizes, and times of the profile files are not hidden.

`tnomd` under a supervisor reads its password from a file descriptor, a
file (`--password-file`, `TNOMD_PASSWORD_FILE`), or a systemd credential
([tnomd as a service](server-service.md)). a password file is a secret on
disk: whoever reads it opens the server profile. `tnomd` refuses a file
that the group or the others can write, and warns about a file that the
others can read. there is no password source in the environment, because
the environment of a process shows in `/proc/PID/environ`,
`systemctl show`, and `docker inspect`.

the macOS GUI keeps an optional copy of the profile password in the
Keychain (plan B). the item is a plain generic password that belongs to the
app. the Touch ID check is made by the code of the app, not by the OS,
because the biometry access control (plan A) fails with `-34018` for an app
with an ad-hoc signature. a program that runs as the same user and passes
the Keychain access rule can read the password with no Touch ID. the opt-in
covers a stolen unlocked screen less than a sealed item would. a user who
does not accept this limit answers "No" to the Touch ID offer and types the
password at each start.

the Settings window of the GUI shows a device link code as text and as a QR
code. the toolkit needs a string that is not zeroized for the text, so the
GUI copies the shown code into one. the copy can stay in freed memory. the
terminal has the same limit, because the strings of ratatui are not
zeroized. the code lives at most 10 minutes and works one time.

the GUI keeps a pasted code in the input field when the person cancels the
sheet "Send a code?": the field text is not zeroized, and the undo history
of the field can keep it after an edit.

the reply to a link goes to an answer slot of the join box. the read token
of the slot is random on the new device and is not in the code, so a person
who sees the code cannot read the slot, and has the link secret only. the
reply is also sealed with HPKE to a one-time key that the new device makes
and keeps, so a seen code gives only the ciphertext: no log tokens and no
enrollment secret. a seen code gives the same as before (the stranger can
request a link, and the SAS, which covers that key, and the approval on the
first device stop it). a code that is not seen gives nothing. the new
device needs no enrollment secret of its own, so a person with only the
first device can start a new profile.

the profile lock (`profile.lock`, an advisory `flock`) stops two honest
clients from writing one profile. it does not stop a hostile program of the
same user, which can read the files or ignore the lock. it also needs a
local file system.

deletion cannot remove text that a person already read, and a changed
client can ignore a deletion. the server removes the ciphertext, but an old
copy can stay when a retried append stored a text twice, or when the manage
token changed before the removal. erased text can stay in free pages of the
database until SQLite reuses them.

an own name is chosen by its owner, so it never selects a member and shows
only as a hint: smaller and grey in the macOS and iOS clients, `~NAME` in
the terminal. a sign (`⚠`, or `!` in the terminal) marks an own name that
two members use; it does not depend on a color only. a message shows long
names cut, so two names with the same start can look the same there; the
list of members shows them whole. the same own name in two groups links the
groups for members of both; the client warns about it. any member with send
can make rename commits; each must change the name, and the rate limit of
the log applies.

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
