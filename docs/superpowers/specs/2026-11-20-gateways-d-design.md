# gateways stage D: the join and the codes

## status

owner decisions of 2026-11-20, from a design discussion. stage D follows
stage C ([the stage C design][c], merged to `master` as `058fe02`). it is
the input of a plan; no code of stage D exists yet. the project is not
published, so stage D can change formats with no reader of the old ones.

## intent

an approver of a group join today sees a random local name and nothing
more: no text from the joiner, no way to check on another channel that the
request is from the expected person. a receiver of a direct code does not
know whose invitation it is. each new direct code makes a chat with the
name "new chat", so the person who made some codes cannot tell the chats
apart. a reject is local, so a rejected request keeps its slot in the join
box for 14 days, and the joiner waits with no answer. each code text starts
with the same visible base64 of its magic, so an observer of a channel can
tell an invitation, and its kind, by its look.

stage D fixes these points, and closes the protocol follow-ups of stage C
about the answer size and the key-list suite.

## goals

- a joiner of a group types a note for the approver; the approver sees the
  note and a request code that both sides can compare on another channel;
- a reject sends an answer: the slot is free at once and the joiner sees
  "refused"; an attempt that ends with no answer also shows a clear line;
- the person who makes a direct code types a local name of the new chat,
  and can add a note for the receiver; the receiver sees the note before it
  accepts the code;
- each code that a person hands over (`IMINV`, `IMLNK`, `IMVCH`) looks
  random after `im:`: no visible magic, and a length that does not tell the
  kind;
- JSON payloads between clients ignore unknown fields, so that later
  versions can add fields;
- `MAX_ANSWER` is a real limit with a test; the key-list suite has bounds.

## non-goals

- the redeem of a voucher in an open profile (stage E, `BUGS.md` "a profile
  with no registration cannot get one");
- the removal of enrollment and of `ims1:` (stage E); `ims1:` keeps its
  form;
- "send to a chat" for a code (`BUGS.md` "a group code cannot be sent to a
  person in a chat");
- the other points of "the screen of a new invitation code" in
  `docs/backlog.md` (after "close", "Copied", cancel), unless the new
  sheets touch them anyway; see "left to the builder".

## anti-goals

- a note that stays after the decision: the note of a joiner exists only
  for the approval and goes away with the request; it must not reach the
  MLS leaf, the group state, or the other members;
- a default or a prefill of a text that a person sends about itself (a
  joiner note, an own name, a code note): one own text in two chats links
  them, see `docs/backlog.md`, "group join name and request code". a local
  name made from a text that the other side sent is not such a prefill (see
  D2, part 2);
- a refusal that the server can read or forge. the server can tell a
  refusal from a welcome by its size and by the commit that follows a
  welcome; stage D does not hide that (Claude's call: a padded refusal
  would hide little, because the log shows each add).
- a code form that an observer can classify by a fixed prefix or by a size
  of one kind only.

## decisions of the owner

1. the word on screens is **note**, not "says". this covers the note of a
   joiner, the note of a direct code, and the own-name hint that today
   shows as "says: NAME" (`own_name`).
2. the note of a joiner does not stay: it serves the approval only. after
   the approval the approver names the member as it wants; the local name
   stays random as today. a note goes only with a link code; a one-time
   code admits with no approval, and nobody reads a note (stage E).
3. JSON between clients ignores unknown fields, so that a later version can
   extend it (no `deny_unknown_fields` there).
4. a reject must show to the joiner as an explicit "refused". an attempt
   that ends by its time shows an explicit line as well.
5. a new direct chat asks its creator for a name: "New chat → name →
   Create", as "New group → Group name → Create" does today. the name is
   local; it lets the creator tell its chats apart.
6. a direct code carries a note from its creator for the receiver. a group
   code has no note: its group title already shows to the receiver. "do it;
   if I do not like it, we change it."
7. codes must not show their kind by a visible prefix. this is part of
   stage D.
8. old code forms may stop working: the project is not published.
9. each JSON payload between clients has a version number. a new optional
   field keeps the version; a change of meaning raises it.

## approaches

### the refusal

1. a new reply kind on the server (`Reply::Refused` or a flag on `Answer`).
   the server learns which requests were refused; a new operation needs a
   feature name in `hello`.
2. the existing `Answer` operation with a sealed refusal record as its
   body. the server stores an opaque blob as for a welcome; an answer
   already frees the slot (a row with an answer is not open).

chosen: 2 (Claude's call, owner handed over the how). no server change, no
leak to the server, and only a holder of the code secret can make the
record.

### the code envelope

1. a separate hidden form for each family (`IMINV`, `IMLNK`, `IMVCH`).
2. one envelope for all families: `im:` + base64url(salt ‖ sealed body),
   the body padded to a fixed size; a reader opens the envelope, then reads
   the magic inside.

chosen: 2 (Claude's call). one place for the logic; it also closes the
backlog point "magic lists: use one shared table".

### the order of work

one branch `feat/gateways-d`, part D1 then part D2, a full workspace run at
the end of each part (Claude's call).

## the design

### D1, part 1: the note of a joiner

- `JoinRequest` (`crates/im-core/src/group/contact.rs`) gets an optional
  field `note`. it has the rules of `valid_own_name` (`extension.rs:224`);
  an invalid note on receipt shows as no note.
- the joiner types the note in the join step of a group code. the field is
  empty each time, with no default and no prefill. an empty note is valid.
- the note is not in the key package: `start_group_join` keeps
  `Extensions::empty()` (`client/join.rs:67`).
- the approver stores the note with the request (`StoredRequest` in
  `client/state.rs:298`) and shows it as "note: TEXT". the note goes away
  with the request at approve, reject, or the end of the invitation.
- `ChatView.requests` (`client.rs:291`) carries the note and the request
  code of each request, not only the local name.

### D1, part 2: the request code

- the code = the first 72 bits of SHA-256(`"im-request-code-v1\0"` ‖ group
  ID ‖ the signature key of the leaf in the key package), shown as 12
  symbols of `identity/` (6 bits each, `identity/symbols.rs`).
- the joiner computes it from its own signer and the group ID of the code
  and shows it while the attempt waits. the approver computes it from the
  key package and shows it next to the request. no wire change.
- the code does not block anything: the approver may compare it or not.

### D1, part 3: the refusal and the end of an attempt

- `reject` (`client/group.rs:437`) writes an answer to the request (its
  `Target::Answer`) before it drops the request. the answer body is a
  sealed refusal: an AEAD record under a key from the invitation secret and
  a label of its own, bound to the request (for example by the hash of the
  request bytes or of the key package). the server sees an opaque blob.
- who can make a refusal: the server takes an `Answer` only with the
  `manage` token of the join box (`im-wire/src/lib.rs:223`), which only the
  devices of the chat that made the box hold. another holder of the code
  knows the secret but cannot post an answer; the server can post but does
  not know the secret. `docs/threat-model.md` says so.
- an auto-admitted request is not refused by hand; a reject applies only to
  waiting requests, as today.
- the joiner (`await_welcome`, `client/sync.rs:782`) reads each answer
  record: a welcome joins as today; a valid refusal closes the attempt with
  the problem "refused". a record that is neither is skipped.
- a send of the refusal that fails on the network stays in the outbox and
  goes at the next sync, as other answers do; the local request is gone at
  once.
- an attempt that ends by its time (`waiting_is_over`, `end_join`) sets a
  problem of its own that the screens show as an explicit line ("the
  invitation ended with no answer"), in the GUI and in the terminal.
- a direct join has no approval step; it gets no refusal.

### D1, part 4: unknown fields and versions

- the JSON payloads that one client makes and another client reads drop
  `deny_unknown_fields`: `JoinRequest`, the refusal record, and each other
  payload of that kind (records in a chat log, access asks and grants, link
  requests). the builder lists them in the plan.
- the local state in the vault and the server wire types keep
  `deny_unknown_fields` (Claude's call): there an extra field is a defect,
  and the wire has `hello` and named features for growth.
- each such payload has a field `version` (owner decision 9). the ones with
  no version today (`JoinRequest`, the `App` records of a chat with no
  `version`) get `version: 1`; the refusal record starts at 1.
- the rule of growth: a new optional field keeps the version, and an older
  reader skips the field. a change of the meaning of a field, or a new
  required field, raises the version; a reader refuses a version that is
  not its own and shows "newer version" (the strict check
  `version == VERSION` stays).
- `docs/protocol.md` states this rule once for all client payloads.

### D1, part 5: the word "note"

- the hint of an own name in a group shows "note: NAME" in place of "says:
  NAME", in `im-gui` and in `im`.

### D2, part 1: the name of a new direct chat

- `create_invitation` (`client.rs:903`) takes a local chat name; the
  fallback "new chat" (`client.rs:1659`, `transfer.rs:246`) goes away for
  new codes. the name has the rules of a local name.
- the GUI "New chat" sheet and the terminal command that makes a direct
  code ask for the name first; Create is off while the name is empty.
- "New group → Group name → Create" stays as it is.

### D2, part 2: the note of a direct code

- a direct code (with or without a right) carries an optional note of its
  creator, with the rules of `valid_own_name`. the field is empty each
  time.
- the receiver sees the note before it accepts: "Enter a code" shows what
  the code is (a direct chat with its note, or a group with its title) and
  then Accept. for a group code the same step has the field of the joiner
  note (D1, part 1). the terminal `/join` shows the same before it posts,
  or takes a confirm step (the builder chooses the terminal form).
- the receiver's local name of the new chat starts as the note, when the
  note is valid, else as a random local name; the receiver can rename it
  (Claude's call: the note is the text of the creator, so it links no chats
  of the receiver). the note does not go to the server.

### D2, part 3: the code envelope

- one module in `im-wire` (the voucher is in `im-wire/src/voucher.rs` and
  `imd` makes vouchers) owns the envelope: text = `im:` + base64url(salt ‖
  sealed). the salt is 16 random bytes; the key = SHA-256(an envelope label
  ‖ salt); the cipher is XChaCha20-Poly1305 with a fixed nonce (one key for
  each salt); the tag catches typos.
- the sealed body is the code of today with its magic first, padded to the
  next size of a small fixed set, so that the kinds of one family share
  sizes where they can (for example a direct code with and without a
  right). the builder chooses the sizes from the real lengths and the QR
  limits.
- the envelope gives no secrecy: the key is in the text. it removes the
  fixed look and the size of each kind.
- each reader (`ContactCode::read`, `link_code.rs`, `Voucher::decode`,
  `is_chat_code`, `secret_kind` in `im-app/src/commands.rs`) opens the
  envelope first and dispatches by the magic inside, from one shared table
  of magics.
- the magics inside get new numbers (for example `IMINV008`, `IMLNK005`,
  `IMVCH002`), so that a text of the old form reads as "older version".
  `ims1:` keeps its form until stage E.
- one code has one text: a decode accepts only the canonical form (correct
  padding, no extra bytes), as the readers do today.

### D2, part 4: bounds

- `MAX_ANSWER` (`im-wire/src/lib.rs:158`) gets its own value below
  `MAX_ENVELOPE`, large enough for a welcome of a full group and for the
  refusal record; the server check (`im-server/src/lib.rs:1128`) gets a
  test.
- the key-list verify takes a suite of 1 to 255 bytes and refuses an empty
  or a longer one (`im-wire/src/keylist.rs:97`).

## constraints

- the client and the server live in one repo and change together; there is
  no deployed old version to keep.
- old code texts stop working (owner decision 8), but a profile on disk
  keeps loading: each new field of the vault state is optional with a serde
  default, so no migration step is needed (Claude's call). a code of an old
  form shows "older version".
- secrets stay in `Zeroizing` memory as today; the envelope must not leave
  a code body in a plain buffer.
- documentation changes in the same change (`AGENTS.md`): README.md,
  `docs/features.md`, `docs/protocol.md` (the envelope, the refusal, the
  request code, the note), `docs/threat-model.md` (what the envelope hides
  and what it does not; the note is a claim of the joiner, not an
  identity), `docs/storage.md` (the note in a stored request).
- the backlog items that stage D closes are removed from `docs/backlog.md`
  at the merge.

## left to the builder

- the exact sizes of the padding set, the value of `MAX_ANSWER`, and the
  labels of the keys;
- the binding of a refusal to its request;
- the terminal form of the note and of the confirm step;
- the problem names and the screen texts, in plain English;
- the screens of the request code (emoji, words, or both, as the
  verification code does);
- whether the new sheets also fix "Copied" and a cancel that makes nothing
  (points 4 and 5 of "the screen of a new invitation code"), when it costs
  little.

## links and references

- [the stage C design][c]
- `docs/backlog.md`: "group join name and request code" (the owner rule of
  2026-11-13 on no default name), "a flood of requests into a group link",
  "the screen of a new invitation code", "gateways stage C follow-ups"
- `BUGS.md`: the open defects that stage D does not fix

[c]: 2026-11-15-gateways-c-invitations-design.md
