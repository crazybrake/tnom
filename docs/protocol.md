# chat protocol contract

## status

version 4. version 2 replaced the first-chat queues and grants with one log
for each chat and one identity for each chat. version 3 adds record
deletion, record digests, and the hash chain of a group log. see
[ADR 0004](adr/0004-identity-and-log-for-each-chat.md). there is no
compatibility with versions 1 and 2, their profiles, their codes, or their
groups. groups use the same log and add roles, rights, and invitations; see
[groups](#groups).

## encoding and limits

all integer lengths in binary encodings are unsigned big-endian values. all
timestamps are Unix seconds. obtain random identifiers and secrets from the
operating system random source.

each service frame is a four-byte length followed by one UTF-8 JSON object.
the server reads the requests of one connection in order and answers each
before it reads the next, so a client may write several requests before it
reads the first reply (a pipeline) and gets the replies in the same order,
each with the `request_id` of its request. a client that pipelines sends
reads only and checks each `request_id`; a reply out of step ends the
connection. the length excludes its own four bytes. reject zero-length
frames and lengths above 262144 bytes before reading or allocating the
body. requests and responses have `version: 4`. the server takes the
versions `MIN_VERSION` to `PROTOCOL_VERSION` (both 4). it reads `version`
before the strict parse of the operation: a version under `MIN_VERSION`
gets the error code `upgrade` (the client shows "Update the app to use this
server"), and a version over `PROTOCOL_VERSION` gets `invalid`. there is no
compatibility with version 3.

`hello {}` asks for the range and the features of the server. the reply is
`hello {min, max, features}`: `min` and `max` are the versions that the
server takes, and `features` is a sorted list of names (`answers`,
`balance`, `invite_state`, `make_right`, `transfer-v1`). a side uses a
feature only when the peer named it. the client sends one `hello` for each
new connection when it needs the features, and keeps the set until the
connection drops.

use strict schemas: reject unknown fields, duplicate fields, wrong types,
and trailing data. binary JSON fields use base64url without padding, in the
canonical form.

limits are:

- maximum encoded frame: 524288 bytes.
- maximum record: 262144 bytes before base64 encoding (the commit of a
  group of 300 members with 5 devices each is about 140 KB).
- maximum message text: 32768 bytes of valid UTF-8.
- maximum join request: 8192 bytes. its JSON holds `version` (now 1),
  `key_package`, and an optional `note`; a reader skips unknown fields and
  refuses another version.
- maximum fetch batch: 32 records or join requests.
- record retention: 14 days. each log keeps at most 64 MiB of payload, and
  the oldest records go first. all logs together keep at most 8 GiB.
- append rate: each log takes at most 300 appends and 16 MiB in each 60
  seconds. a log that nobody used for 8 weeks goes away; a read or an
  append marks a log as used at most once a day, so that a read writes
  nothing to the server database (no fsync for each `fetch`).
- each log: at most 16 join boxes. each join box: at most 64 open requests
  (rows with no answer; an answered row does not count, and the log limit
  bounds it).
- maximum concurrent service connections: 64; request timeout: 10 seconds.

## rules of protocol changes

from release 0.1, an older client keeps working with a newer server:

- an operation and a reply of a released version keep their form and their
  meaning. a new field is optional and has a default.
- a new operation comes with a named feature in `hello`; a client sends it
  only to a server that names the feature (as `watch-v1` and
  `transfer-v1`).
- a server answers a frame whose head it reads but whose operation it does
  not know with `invalid` and the request ID of the head; the connection
  stays (`an_unknown_operation_gets_invalid_and_the_connection_stays`).
- `MIN_VERSION` goes up only in a new release, with the code `upgrade`, and
  the release notes say so.
- the stored frames of each release (`samples/`) must parse and get a reply
  from each later server.

## operations

the server stores SHA-256 hashes of tokens and never the tokens. log and
box IDs and all tokens are random 32-byte values.

| operation | access | reply |
| --- | --- | --- |
| `check_enrollment` | enrollment token | `done` |
| `create_log` | enrollment token or chat token | `log` with the log ID |
| `append` | write token | `appended` with the sequence number |
| `fetch` | read token | `records` and the oldest number |
| `create_join_box` | see below, and manage token | box ID, write token |
| `post_join` | box write token | `posted` with the request number |
| `answer` | manage token of the box log | `done` |
| `fetch_answer` | read token of the answer | `answer`, with the bytes or none |
| `fetch_joins` | manage token of the box log | open requests |
| `close_join_box` | manage token of the box log | `done` |
| `rotate_tokens` | manage token | `done` |
| `delete_record` | manage token or record token | `done` |
| `token_keys` | none | `token_keys` |
| `redeem` | registration right | `registered` |
| `issue` | registration secret | `issued` |
| `exchange` | tokens of a valid key | `issued` |
| `delete_log` | manage token of a paid log | `refunded` |
| `objects` | none; needs `transfer-v1` | `objects`, the endpoint or none |

- `create_log` takes the three token hashes, and `log_kind`: `chat` (also
  when it is missing) or `transfer`. a transfer log is a one-time log for a
  large object, such as the history of a person for a new own device. it
  needs the feature `transfer-v1`. a server of before cannot read a frame
  with `log_kind` (or `objects`) and closes the connection, so a client
  sends it only to a server that names the feature. a client of before
  never sends it. a transfer log takes no join box (`create_join_box` gets
  `invalid`), because a join box makes room by the drop of old records.
  each record of a transfer log counts its size and 1 KiB more in its
  limits, so empty records cannot pass them.
- `watch {logs, wait}` waits for news in the logs of a client. `logs` is a
  list of at most 1024 entries `{log, read, after}`: a log ID, its read
  token, and the last log number that the client has; `wait` is at most 60
  seconds. the server checks each read token (one wrong token makes the
  whole request `unauthorized`) and answers `changed {logs}` at once with
  each log that has a record after `after` or is gone; with no such log it
  waits until a write to one of the logs (an append, a deleted record, a
  join post or answer, a removed log) or the end of `wait`, and answers
  `changed` with those logs, or with no log. the wait holds no lock. a
  write that moves no log number (a join post or answer, a deleted record)
  between two `watch` requests of one connection is news for the second
  one; the server cannot know what a client missed before the first `watch`
  of a connection, so that one answers `changed` at once with each of its
  logs. the `watch` of a client has a deadline of its wait plus 10 s, not
  the 10 s of other requests. a client sends `watch` only to a server that
  names `watch-v1`, on a connection of its own, and sends nothing on that
  connection while the `watch` waits: a closed connection or any byte
  during the wait ends the connection. the server closes a connection with
  no frame for `--idle-timeout` (default 120 s), or that does not read a
  reply for that time, and takes at most `--max-connections` (default
  10000) at one time; for example
  `tnomd --max-connections 2000 --idle-timeout 300`.
- `objects {}` asks where the module of large objects is. the reply
  `objects {endpoint}` names its `host:port`; none means the endpoint of
  the request. a client asks it only when `hello` names `transfer-v1`. the
  reply of `hello` has no field for this, because a client of before
  refuses an unknown field there.
- an endpoint can be an onion address, `NAME.onion:PORT` (a Tor v3 onion
  service; `tls://` is allowed in front). the wire and the codes do not
  change: the address decides the path. a client opens a connection to an
  onion host only through Tor, and to any other host only directly; TLS and
  the pin are the same on both paths. `tnomd` refuses an onion
  `--public-endpoint` that is not a v3 name, and an onion public endpoint
  with a direct `--objects-endpoint`.
- the limits of a transfer log are flags of `tnomd`: `--transfer-log-bytes`
  (default `2GiB`), `--transfer-rate` (default `64MiB` in each minute), and
  `--total-bytes` for all records (default `8GiB`), and
  `--transfer-total-bytes` for all transfer logs together (default `4GiB`,
  less than `--total-bytes`, so that the rest stays for the chats);
  `--objects-endpoint` (default none) sets the reply of `objects`. for
  example
  `tnomd --transfer-log-bytes 512MiB --transfer-total-bytes 1GiB --total-bytes 2GiB`.
  an append over a limit gets `Quota` and drops nothing. a transfer log is
  gone 7 days after its creation: the server removes it at the start of
  each request, so after that each operation on it gets `unauthorized`, as
  for a log that does not exist.
- `append` can carry `record_hash`, the hash of a random record token. with
  that token, the author can later delete the record.
- each fetched record has `seq`, `stored_at`, `payload`, and `digest`, the
  SHA-256 of the payload. a deleted record keeps its number and digest and
  has `payload: null`, so that the log has no holes.
- `delete_record` takes `log`, `seq`, and `token`. a record that is already
  deleted or gone by retention gets `done`, so that a retry never blocks a
  client. a wrong token gets `unauthorized`.
- the server knows no epochs. each record is opaque, and the log order is
  the order of the appends. members, not the server, decide which commit
  counts; see [commit order](#commit-order).
- `rotate_tokens` sets new read, write, and manage hashes for a log. the
  old tokens stop at once.
- an append above the rate gets `quota`.
- `post_join` to a closed box gets `closed`, except a post of the same
  bytes and the same `answer_hash` as a stored request: it gets the number
  of that request (another hash gets `conflict`). a request above the limit
  gets `invalid`, and a box with 64 open requests gets `quota`. a client
  rejects a request on its own side and writes no answer, so a rejected
  request keeps its slot until the server removes it after 14 days.
- `post_join` carries `answer_hash`, the SHA-256 of a read token that the
  joiner keeps. the same bytes with the same hash get the first number; the
  same bytes with another hash get `conflict`.
- `answer` takes `log`, `manage`, `join_box`, `number`, and `answer` (at
  most 184320 bytes, `invalid` over it; the answer of a group join is a
  welcome; a welcome of a large group sends its ratchet tree apart, see
  "the tree of a large group"). it stores one answer for a request. a
  second answer gets `conflict`, an unknown number gets `invalid`, and an
  answer that takes the payload of the log over 64 MiB gets `quota`. the
  payload of a log counts its records, the requests of its join boxes, and
  their answers. `post_join` and `append` get `quota` by the same sum, and
  the total limit of the server counts the same bytes. a trim of a full log
  removes records only. a request or an answer first removes the oldest
  records of its log to make room, as an append does; it gets `quota` only
  when requests and answers alone would pass the limit.
- `fetch_answer` takes `join_box`, `number`, and `read`. it gives
  `answer {answer}`, with `answer: null` before the manager answers. a
  token that does not match the hash, an unknown number, and an expired
  answer get `unauthorized`. the box can be closed.
- a closed box keeps its requests and answers, and `fetch_joins` lists them
  until they go. they go with their log, and 14 days after the answer
  (after the post, when there is no answer). a sweep removes them for each
  box, open or closed, when a log is made, and before each sum of the
  payload of a log.
- the feature name `answers` in `hello` tells that a server takes
  `answer_hash`, `answer`, and `fetch_answer`. the server database of
  version 3 is not kept; there is no migration of old join requests.
- the server knows no members, names, or links between logs.

### access tokens

a chat token pays for a new log. the tokens are VOPRF tokens (RFC 9497,
VOPRF mode, `ristretto255-SHA512`); see [standards](standards.md). the
server evaluates blinded elements. the blinding hides the token: the server
cannot link an issue to a spend by the token. the connection and the time
of a request do not hide, so an operator that logs connections can link
them (see [a4](threat-model.md#a4-links-by-one-tls-connection)). each token
kind, `chat` and `invite`, has its own key, so a token of one kind does not
pay for the other.

wire forms:

- a blinded element and an evaluated element are 32 bytes; a batch proof is
  64 bytes; a public key is 32 bytes. all are base64url strings.
- a key ID is the full SHA-256 of the public key, 32 bytes.
- a token is
  `{"key": KEY_ID, "token": {"input": 32 bytes, "output": 64 bytes}}`.
- a listed key is `{"kind", "id", "starts_at", "ends_at", "suite"}`.
  `suite` is `ristretto255-SHA512` and is part of the signed key list
  message (the tag is `tnom token key list v2`): the length of the suite
  (one byte) and the suite follow `ends_at` of each key. a suite of 1 to
  255 bytes is valid; a client refuses a list with another suite length.
- a signed key list is `{"counter", "keys", "certificate", "signature"}`:
  `keys` has at most 8 listed keys, `certificate` is the TLS certificate of
  the gateway (DER, base64url), and `signature` is the signature of the TLS
  key over the key list message (ECDSA P-256 with SHA-256, ASN.1 DER,
  base64url).

operations:

- `token_keys {}` gives each key that still verifies, with a current key of
  each kind, in one signed list: `token_keys {list, publics, batch}`.
  `publics[i]` is the public key of `list.keys[i]`, and `batch` is the
  batch size of the gateway (`--token-batch`). the client refuses a `batch`
  of 0 or over 500 (`Problem::Invalid`), checks the list (below), and
  checks that each public key hashes to its `id`. a gateway with no TLS
  identity gets `unavailable`.
- `redeem {right, secret, blinded}` uses a registration right once. a used
  right gets `conflict`, an unknown right `unauthorized`, a right past its
  `expires_at` `expired` until the gateway deletes it, then `unauthorized`.
  a voucher right has no end. `secret` is a random 32-byte value of the
  client; the server keeps its SHA-256 only, and a known secret gets
  `conflict`. `blinded` has 1 to the batch size (default 50) plus one
  elements: the first batch of chat tokens and one token for the self
  group. the reply is `registered {evaluated, proof, key}`, with one proof
  for the batch.
- `issue {secret, kind, blinded}` gives a batch of `kind` (`chat` or
  `invite`) tokens to the registration of `secret`. an unknown secret gets
  `unauthorized`. `blinded` has 1 to the batch size elements. the reply is
  `issued {evaluated, proof, key}`. the budgets below bound a batch; a
  batch over a budget gets `quota` and changes nothing.
- `make_right {token, right_hash, expires_at}` spends one `invite` token
  and stores a one-time right of kind `invite` under `right_hash` (the
  SHA-256 of a 32-byte right that the client keeps). the reply is `done`.
  the spend and the insert are one transaction, so a refusal spends
  nothing. `expires_at` (seconds, server clock) must be after now and at
  most 30 days from now, else `invalid`. a `right_hash` that the gateway
  knows gets `conflict`. a token of the wrong kind or a forged token gets
  `unauthorized`, a spent token `conflict`, a token of an ended key
  `expired`. the gateway names no inviter and no invited person: the right
  and the token are not linked, and `redeem` of the right makes a
  registration with the delay of an invited person. the feature name is
  `make_right`.
- `balance {secret}` gives `balance {invite, next_at}` for the registration
  of `secret`: the invitation budget after the refill, and the time of the
  next refill. in the delay of an invited registration `invite` is 0 and
  `next_at` is the end of the delay. at the maximum `next_at` is 0. an
  unknown secret gets `unauthorized`. it changes nothing. the feature name
  is `balance`.
- `invite_state {secret}` gives `invite_state {invite, next_at, delayed}`:
  `invite` and `next_at` as `balance`, and `delayed`, true while a
  registration from an invitation right waits for its first invitation
  (`now < delay_until` of the registration). a spent budget is not a delay.
  an unknown secret gets `unauthorized`; it changes nothing. the feature
  name is `invite_state`; a client sends it only to a server that names it,
  and `balance` stays for older clients. example:
  `{"op":"invite_state","secret":"…"}` gives
  `{"kind":"invite_state","invite":0,"next_at":1764288000,"delayed":true}`.
  the TLS client validates this exact request/reply pair, including in
  batches; a `balance` reply to `invite_state` is rejected.
- `create_log` takes `enrollment` or `token` (a chat token), not both and
  not none, else `invalid`. a log made with a token is paid.
- `create_join_box` takes `enrollment`, `token`, or none of them. with
  none, the log must be paid: one chat token pays for a log and its boxes.
  a log of the enrollment with no token gets `unauthorized`. a token on a
  log that is paid already gets `invalid`, and the token is not spent.
- `delete_log {log, manage, blinded}` removes a paid log with its records,
  join boxes, and join requests, and gives back one chat token:
  `refunded {evaluated, proof, key}`. a wrong manage token or a log that is
  gone gets `unauthorized`, so a log refunds once. a log of the enrollment
  gets `invalid`. the client sends `delete_log` when a person deletes a
  chat, and only when this device paid the log with a token and holds its
  manage token, the gateway has a registration and is not halted, and
  nobody else reads the log: a direct chat that the peer did not join or
  that the peer left, or a group with no other member; in both cases the
  profile has no other own device in the chat. a halted gateway gets no
  `delete_log`, because a refund is a new token under its key. a `refunded`
  with a key that is not the current chat key of the held list is refused.
  the chat is deleted on this device first, and a failed request does not
  stop the delete of the chat on this device, and the place does not return
  then. if the gateway removes the log and the reply is lost, the place is
  lost for good, because a retry gets `unauthorized` (the client sends no
  retry). a device that learns of the delete from another own device sends
  no `delete_log`. the client also sends `delete_log` for a log that a
  token paid when the next request of a new direct chat fails (the join box
  of `create_contact`, or the join post of `join`, for example a code that
  was used), and puts the token back by the same rules. the error of that
  request stays the error of the person, and a failure of the clean-up is
  not shown. limit: the chat is saved after that request, so a crash or a
  lost connection between the spend of the token and the save leaves a log
  that no chat holds, and the place is lost. a saved "pending log" is in
  the backlog.
- `exchange {kind, tokens, blinded}` spends tokens of a key that still
  verifies and gives the same count of tokens with the current key. the
  counts must match and be 1 to the batch size, else `invalid`.

the signed key list. the gateway signs its list of token keys with its TLS
key. so the gateway cannot give one person a key of its own with one
counter without the proof of a split: two lists of one counter with other
keys. the client finds it only when two persons compare lists (see
[a3](threat-model.md#a3-a-hostile-operator-splits-the-token-key)). the keys
rise strictly by (kind, `starts_at`), `chat` before `invite`: one order, so
that equal sets are equal lists. if the list of today is not the stored
list, the counter goes up by 1 (the first list is 1), and the gateway signs
and stores the new list in the transaction of the request. so a turnover, a
rotation, and an old key that leaves each make a new counter, and the
counter never goes down. the signed bytes are, in this order:

| bytes | value |
| --- | --- |
| 21 | the tag `tnom token key list v1` and a zero byte |
| 32 | the pin: SHA-256 of `certificate` |
| 8 | `counter`, big-endian |
| 1 | the count of keys |
| 1 | the kind of the key: 0 `chat`, 1 `invite` |
| 32 | the ID of the key |
| 8 | `starts_at`, big-endian |
| 8 | `ends_at`, big-endian |

the last four rows (49 bytes) repeat for each key, in list order. a list of
one key is 111 bytes. a client checks a list in this order: more than 8
keys or keys out of order is a form error; SHA-256 of `certificate` must be
the pin of the gateway; the signature must verify with the public key of
`certificate` (ECDSA P-256 with SHA-256, the form of a TLS 1.3
`CertificateVerify` with `ecdsa_secp256r1_sha256`). each other failure, and
each other key type, is a signature error. a peer cannot make such a list,
so a list that a peer passes on is as good as a list from the gateway.

how the client pays. a gateway with a registration pays each new log with
the first chat token of its stock; a gateway with an enrollment secret and
no registration pays with the enrollment. a halted gateway takes no token,
but its enrollment secret still pays when the profile holds one; with no
enrollment a new log there fails with `NoAccess`. a join and a link make no
log. a log that a token paid has its join boxes with `create_join_box` and
no payment.

- stock: when the stock is under 10, the client sends `issue` with the
  batch size that `token_keys` named (never a constant) before the log. on
  `quota` the count halves down to 1 and the `issue` is sent again. when 1
  is refused, the gateway is dry: the process sends no more `issue` to it,
  and a new chat with an empty stock fails with "Chat limit of this server
  reached". a `quota` with tokens in the stock is no error. an `issue` of a
  gateway that has not shown its list in this process comes after a
  `token_keys`.
- a token stays in the stock until the server answers: success, `conflict`,
  `expired`, and `unauthorized` remove it; a network error and
  `unavailable` keep it. a `conflict` or `unauthorized` means that the
  token was spent (for example the reply was lost), so the client pays
  again with the next token, at most 3 more times. `expired` also reads the
  key list again.
- key list: the client sends `token_keys` before its first `issue`, after
  `expired`, and in a sync when its clock is past `ends_at` of the current
  chat key. it checks the signature against the pin, that `publics` has one
  key for each listed key, and that each public key hashes to its `id`,
  else the gateway is halted with `BadKey` and no `issue` follows. it
  compares the list with the held list and with the list that a peer told
  (see "keys record"): a lower counter, or one counter with other keys,
  halts the gateway with `KeySplit`. else it saves the list, the keys, and
  the batch size. a halted gateway takes no list until
  `Client::resume_gateway`. the current key of a kind is the listed key
  with the greatest `starts_at`; the clock of the client never decides if a
  token is valid. a token of a key that is not listed is dropped; a token
  of a listed key that is not current goes in `exchange` requests of at
  most `batch` tokens and is replaced by a token of the current key. an
  `issue` or `exchange` reply with another key than the current one is
  refused.

budgets. each setting is a flag of `tnomd`; the README, section "access
settings of the server", has the table and more examples:

- chat: a registration may hold at most `--chat-budget` (default 1000)
  issued chat tokens. `issue` and the chat tokens of the first `redeem`
  batch count; the extra self group token, `exchange`, and a refund of
  `delete_log` do not. a deleted log gives a token back, but not budget.
  example: `tnomd --chat-budget 500`.
- invite: the balance starts at `--invite-start` (default 3), refills by 1
  each `--invite-refill-days` (7), and stops at `--invite-max` (20).
  `issue` refills the balance from the server clock, then spends one for
  each token. a registration from an invite right gets no invitation token
  for `--invite-delay-days` (7); a voucher registration has no delay.
  example:
  `tnomd --invite-start 2 --invite-refill-days 14 --invite-max 10 --invite-delay-days 3`.
- batch: `--token-batch` (default 50) tokens in one batch, for example
  `tnomd --token-batch 25`. a key lives `--token-period-days` (30), for
  example `tnomd --token-period-days 14`.
- daily ceiling: `redeem` over `--daily-registrations` (default 200) new
  registrations in a UTC day gets `quota`, and the right is not spent.
  example: `tnomd --daily-registrations 50`.
- the delay refusal shares `quota` with the budget refusals: an `issue` of
  invite tokens during the delay gets `quota` too.
- each refusal by a budget counts in `quota_refusals` of the day. an
  `exchange` counts in `exchanged`, not in `spent_chat` or `spent_invite`.

access right (library form, stage C): `AccessRight` holds the endpoint, the
pin, a right made by `make_right`, its end, the two key IDs that the maker
saw, and the period start of each of those keys. `encode_bytes` writes, in
this order: the endpoint length (2 bytes, big endian), the UTF-8 endpoint
(1 to 1024 bytes), the pin (32 bytes), the right (32 bytes), `expires_at`
(8 bytes, big endian, seconds), the chat key ID (32 bytes), the invite key
ID (32 bytes), the chat key start (8 bytes, big endian, seconds), and the
invite key start (8 bytes, big endian, seconds). the total is 2 plus the
endpoint length plus 152 bytes. there is no version byte and no check sum;
the code that holds it has a magic. any other length is refused. the holder
reads `token_keys` of the gateway and checks the list as for a voucher. a
split is a key of the same kind and the same period start with another ID
than the named one. then no `redeem` is sent and the client says so. the
code is unsigned, so the client halts nothing and saves nothing for it. a
named key that the list lacks, with no key of its kind and start, is a
turnover or the end of a period and no split; a newer key beside it is no
split. the gateway decides on the right. then the client does the redeem
below; a right ended by its `expires_at` gets `expired` (`unauthorized`
after the gateway deleted it), and the client says that the code has ended.

voucher code: `tnomd --voucher N` (for example `tnomd --voucher 5`) prints
N codes, one on each line. a code is `tnom:` and the base64url form, with
no padding, of: the magic `IMVCH002` (8 bytes), the endpoint length (2
bytes, big endian) and the UTF-8 endpoint (1 to 1024 bytes), the server pin
(32 bytes), the right (32 bytes), and the first 4 bytes of the SHA-256 of
all before. these bytes go into the [code envelope](#code-envelope): the
text is `tnom:` and the envelope, not the plain base64url form. the client
sends the right in `redeem`. a plain code with the magic `IMVCH001` (the
form before stage D) is read as "This code is from an older version; ask
for a new code" and is never decoded: print new vouchers with
`tnomd --voucher N --qr`. a `tnom:` code with the stem `IMVCH` and a number
above 2 gives "This code is from a newer version; update the app". the old
form `imv1:` (the version byte 1 in place of the magic, then the same
fields) keeps its form: it is still read until stage E and is not written.
a voucher is no chat code and no link code: the readers of those codes
check their own magics.

`tnomd --voucher N --qr` (default off; an error without `--voucher`) prints
each code with a QR code below it, drawn as the QR code of the server code.
an empty line follows each QR code.

```sh
$ tnomd --voucher 2 --qr --public-endpoint gw.example.org:7443
```

the client redeems a code as follows. it reads and checks `token_keys`. if
the gateway holds a pending secret (`Gateway.pending`, see
[storage](storage.md)) from an earlier try, it sends `issue` with that
secret and `batch` blinded elements, and the right of the code is not sent.
a good reply, or `quota` (the server checks the registration before the
budget), shows that the registration is the pending secret: the client
keeps it, with the tokens of a good reply, and the redeem ends with
success. `unauthorized` shows that it is no registration, and the client
goes on with the same secret. with no pending secret the client makes a
random 32-byte secret and saves it as pending, with the gateway if it is
new, before the request. then it sends `redeem` with `batch` blinded
elements (`batch` plus one when the gateway is the first one and the
profile has no self group). a `registered` reply is saved with the
registration, the keys, and the tokens, and `pending` is cleared, in one
transaction. `conflict` may be the earlier try of this client, so the
client sends the `issue` probe once with the secret of the request: a good
reply or `quota` proves the registration, `unauthorized` gives `Used`.
`unauthorized` is a damaged or unknown code, and `quota` a day with no free
place; for both the server took nothing and the client clears `pending`.
when the reply does not come (a network error or a timeout), the server may
have used the right. the client keeps `pending` and says that the server
did not answer and that the same code must be tried again; the next try
finds the registration with the probe, also after a crash of the client.
what stays: the first batch of the lost `registered` reply is lost, and the
probe takes a second batch from the budget; a start by another way
(`initialize` with a server code or a link) over a half voucher state drops
the pending secret, and so does a first start with a voucher of another
pin: a voucher that the server used is then lost; the secret is on one
device. on this path a bad key list of the gateway gives `Problem::Invalid`
and no halt, because the check runs on a copy of the gateway entry (a new
one, or the entry of an enrolled profile) and the found split is not kept.

the server checks a token in this order, all in the transaction of the
operation:

1. parse the request; a wrong batch size gets `invalid`.
2. find the key of the token by its ID. a key that is out of its validity
   or unknown gets `expired`; a key of the other kind gets `unauthorized`.
3. verify the token under that key in constant time. a bad token gets
   `unauthorized`.
4. spend it: add the SHA-256 of its input to the spent set of that key. a
   token that was spent before gets `conflict`.
5. do the operation. if the operation fails, the transaction rolls back and
   the token is not spent.

the limits of the flags: `--token-batch` at most 500, so that an exchange
of a full batch (about 130 KiB) fits into one frame, and each flag of days
from 1 (the delay from 0) to 3650.

emergency turnover: `tnomd --rotate-token-keys` (stop the server first)
ends the current keys of both kinds and makes each old token `expired` at
once; the next `token_keys` or `issue` makes new keys. example:
`tnomd --rotate-token-keys`.

a key issues for one period (default 30 days) and verifies for one more
period. two periods after its end, it leaves with its spent set. an error
reply never holds token bytes.

## codes

a person sees these codes as text. this table has all of them. each new
code gets a row in the same change.

| text | magic | made by | holds | life | used in |
| --- | --- | --- | --- | --- | --- |
| `ims1:` server code | version byte 1 | `tnomd --setup` | endpoint, pin, enrollment secret, 4-byte check | no end; the secret serves many people; goes away in stage E | first start of `tnom` and `tnom-gui`, `/enroll` |
| `tnom:` voucher | `IMVCH002` (`imv1:` is read until stage E) | `tnomd --voucher N`, with `--qr` also a QR code | endpoint, pin, right, 4-byte check | no end; one use, one person | first start, `redeem` ([access tokens](#access-tokens)) |
| `tnom:` direct contact code | `IMINV008` | a client | endpoint, pin, join box, join secret, expiry | 24 hours | `/join`, the code sheet of the GUI, first start ([contact code](#contact-code)) |
| `tnom:` group code | `IMINV009` | a member with the right to invite | the same, and the sealed group ID and the invitation kind | one-time code: 24 hours, one use; link: 1 to 30 days, many uses, each with approval | join of a group ([invitations and joining](#invitations-and-joining)) |
| `tnom:` personal invitation | `IMINV010` | a client with an invitation left; costs 1 invitation | a direct code and a right to register | 24 hours (the life of the right) | first start of a clean profile ([contact code](#contact-code)) |
| `tnom:` device link code | `IMLNK005` | a device that the account has (D1) | endpoint, pin, join box, write token, link secret, first leaf, expiry | 10 minutes | link of a device ([link code](#link-code)) |

the five `tnom:` codes share the prefix and differ by the magic, which sits
inside the [code envelope](#code-envelope). a reader takes only its own
magics: a voucher is no chat code and no link code. a magic has a stem of
five letters (`IMINV`, `IMLNK`, `IMVCH`) and a number of three digits. a
known stem with a lower number than the reader takes (for example
`IMINV003`, `IMINV007`, `IMLNK004`, `IMVCH001`) gives "This code is from an
older version; ask for a new code". the stage D forms are `IMINV008`,
`IMINV009`, `IMINV010`, `IMLNK005`, and `IMVCH002`. a plain code of the
older forms (the magic in plain base64url, with no envelope) is only
recognized by its first 8 bytes and never decoded. a higher number gives
"This code is from a newer version; update the app". the check is the same
in all readers (`check_magic` in `crates/im-core/src/codes.rs`).

## code envelope

since stage D each `tnom:` code (direct, group, personal, device link,
voucher) is a text of this form: `tnom:` and the base64url form (no
padding, canonical) of a 16-byte random salt and the XChaCha20-Poly1305
ciphertext of the inner bytes. the inner bytes are: the length of the body
(2 bytes, big endian), the body (the bytes of the code with its magic, as
in the sections below), and zero bytes up to a fixed size. the size of the
inner bytes is 384, 768, 1536, or 2944 (`im_wire::envelope`; the cipher
adds a 16-byte tag); the writer takes the smallest that fits. the key is
SHA-256 over `im-code-envelope-v1`, one zero byte, and the salt. the nonce
is 24 zero bytes: the salt is random for each code, so a key is never used
twice.

the envelope gives no secrecy: anybody who has the text can compute the
key. its aim is that the text shows no kind (no readable `IMINV` prefix in
the base64url) and that the size shows no kind (the padding puts a direct
code, a group code, and a link code into the same few sizes). a reader
trims the text, needs the exact prefix `tnom:` at its start, removes spaces
and line breaks after the prefix (a code that a mail or a chat wrapped),
refuses a text over 4096 characters, and accepts only the canonical form. a
text that does not open is no code. the open offer of a device link keeps
its salt (`LinkOffer.salt`, see [storage](storage.md)), so that the text of
the offer is the same each time it is shown.

## contact code

the body (the bytes inside the [code envelope](#code-envelope)) is:

1. the magic: `IMINV008` for a direct code, `IMINV009` for a group code,
   `IMINV010` for a direct code with a right (a personal invitation).
2. the kind, 1 byte: 0 for a direct chat, 1 for a group.
3. the expiry, 8 bytes. a direct code and a one-time group code live 24
   hours. a group link lives at most 30 days.
4. the server pin, the join box ID, and the box write token, 32 bytes each.
5. the join secret, 32 bytes.
6. the endpoint length, 2 bytes, and the UTF-8 endpoint, 1 to 1024 bytes.
7. a group code only: the random 32-byte MLS group ID, the invitation kind
   (1 byte: 0 one-time, 1 link), and the group title, sealed together with
   XChaCha20-Poly1305. the key is SHA-256 over `im-invite-group-v2`, one
   zero byte, and the join secret. a random 24-byte nonce comes first.

8. a personal code (`IMINV010`) only: the right, 112 bytes after the
   endpoint, in this order: the right secret (32), the chat key ID (32),
   the invite key ID (32), the chat key start (8, big endian), and the
   invite key start (8, big endian). the endpoint, the pin, and the expiry
   of the right are those of the code, so they are not repeated. the kind
   byte is 0. the right is not sealed: the join secret is in the same code.
   the expiry of the code is the expiry of the right (24 hours). the reader
   refuses a code with other trailing data.

9. a direct code (`IMINV008`, or `IMINV010` with a right) ends with the
   note of its creator: one length byte, then that many UTF-8 bytes. length
   0 is no note. the note has the rules of a title (1 to 64 bytes, no line
   break; a build before 2026-12-25 reads a note above 32 bytes as none).
   the encoder refuses an invalid note; the reader takes an invalid note as
   no note and keeps the code usable. a group code has no note. the note is
   a hint for the receiver: it is not authenticated and it never goes to
   the server.

a person with access and an invitation left makes the code with
`Client::create_invitation_on`: one `MakeRight` of 24 hours pays one
invitation. the client reuses a kept right only when it has at least half
of its life left. a person with no registration on the gateway redeems the
right first, then makes the self group, then joins the chat. a person with
a registration joins and does not redeem. a right that was used already
(`Used`) still gives the chat, with no access.

reject a code that is not canonical, has trailing data, is expired, or has
a title that does not match its kind. a code with the magic `IMINV003` to
`IMINV007` is from an older version (`IMINV003` and `IMINV004`: the join
request named a reply log; `IMINV005` to `IMINV007`: the plain form): the
client refuses it with "This code is from an older version; ask for a new
code" and never joins with it. a magic of the stem `IMINV` with a number
above each magic that the reader knows is from a newer version: the client
refuses it with "This code is from a newer version; update the app". any
other magic is invalid. all readers share one check (`codes::check_magic`)
that returns older, newer, or unknown. all codes of one group name the same
group ID, so a client can find its chat or its join attempt for that group.
a joiner accepts only a welcome for that group ID. the sealed part keeps
the group name out of a code that someone sees over a shoulder or in a log.

the endpoint and the server pin of a code are those of the gateway of its
chat. a joiner finds the gateway by the pin; a new pin adds a gateway with
no secret. the chat of the joiner is on that gateway. the joiner makes no
log there and pays nothing. the join needs the server feature `answers`
(`hello`); with a server that does not name it, the join stops with "Update
the app to use this server" before any post, and adds no chat.

a profile may start from such a code alone: it has the gateway of the code,
no secret, and no self group. a joiner needs no access. each action that
makes a log on a gateway with no access (a new contact, a new group, an
invitation or a link, a device link) is refused on the client with "You
have no access to this server. Ask a member for access." no request leaves
the client. a link code or a voucher is no start code here.

## direct chat setup

1. the creator makes a new identity, an MLS group with only this member, a
   log, and a join box. the group context holds the extension `im.group.v2`
   (type `0xF0A2`) with the kind `direct`, the log ID, and the read and
   write tokens. the creator keeps the manage token.
2. the joiner makes a new identity, an MLS key package that lists the
   extension type, and a random 32-byte read token.
3. the joiner posts the join request to the box with `answer_hash`, the
   SHA-256 of the read token. the request is JSON with the key package
   only, sealed with XChaCha20-Poly1305. the key is SHA-256 over
   `im-join-request-v1`, one zero byte, and the join secret. a random
   24-byte nonce comes first.
4. the creator opens the first valid request, adds the key package, and
   appends the commit. it saves the pending commit and the welcome before
   the append, so that a stop repeats only the missing steps.
5. the creator sends the welcome with `answer` into the slot of the request
   (the join box and the number of the request) and closes the box. the
   joiner reads it with `fetch_answer` and its read token. a closed box
   keeps its answers, so a joiner can read after the close. a second
   `answer` gets `conflict`.
6. the joiner reads the welcome, joins, and reads the log ID and tokens
   from the group state.

a second request is not added, because the box is closed and the chat is
ready. a joiner that gets `closed` reports that the code was used.

## messages and receipts

- application data is JSON inside MLS application messages. a text has a
  random 16-byte message ID, the text, and a timestamp. a receipt names the
  message ID.
- each client reads its chat log in order from its cursor. it skips its own
  records by number, because MLS cannot decrypt own messages. a record that
  does not decrypt is skipped and does not stop later records.
- a text is stored once by message ID, and the receiver sends a receipt.
- the cursor, history, and outbox change in one vault transaction.
- if the oldest record on the server is newer than the cursor plus one, the
  chat gets the problem `retention expired`.
- a person who deletes a direct chat first appends a `left` record and then
  deletes the chat on the device. the peer closes the chat with the problem
  `peer left` and a system line; its history stays until it deletes the
  chat too. a closed chat is deleted with no record. an old client does not
  know the record and skips it.

### planned notification boundary

owner decision on 2026-11-30: future iOS notification signals use a
separate relay before APNs. this is an optional transport outside message
encryption, storage, sync, and receipts. a generic push does not carry a
message, chat/message ID, read capability, or server endpoint. the
notification path must not change message delivery semantics or become a
requirement for sync.

only the relay contacts APNs; the message server must have no direct
fallback. the relay uses a different public IP, and APNs requests must not
contain the message server address or hostname. required APNs delivery
routing and provider authentication remain visible to Apple. see the
[iOS boundary](ios.md#planned-push-notification-boundary) and
[metadata threat](threat-model.md#i4-planned-push-relay-metadata).

this records an architecture requirement only. relay routing,
authorization, registration, revocation, and offline cleanup formats are
not specified yet. no notification operation or protocol-version change is
introduced by this decision.

## identity verification contract

the code is SHA-256 over:

1. the ASCII domain `im-peer-verification-v1` and one zero byte.
2. the lexicographically smaller 32-byte signature key of the chat.
3. the lexicographically larger 32-byte signature key of the chat.

the screen shows the code in three views, and `h` cycles them:

- emoji: the first 128 bits as 22 symbols of 6 bits, most significant bit
  first. the last symbol has the last 2 bits and 4 zero bits. rows of 6.
- words: the same 22 symbols as words, for a terminal with no emoji. the
  start view is words when `TERM=linux` or the locale has no UTF-8.
- hex: all 64 lowercase hexadecimal characters in groups of four.

the table of 64 symbols is `SYMBOLS` in
`crates/im-core/src/identity/symbols.rs`. its order is part of the
protocol. each emoji is one wide character, and each word has 3 to 8
lowercase ASCII letters. in a group, each member has its own code with each
other member. each chat has its own keys, so each chat has its own code.
save the exact compared key pair with the verified status. a confirmation
must name the displayed code; a changed code rejects it.

## group state contract

the credential of each member is a `BasicCredential` that holds the
signature key of that chat. in a direct chat only a leaf of the creator
commits updates and group changes. a leaf of the joiner may only add and
remove leaves of the joiner; see [devices](#devices). one more commit is
open to each person: the [return](#return-of-a-person) of the other one. an
authenticated key replacement blocks the chat and needs a new contact code
and a new comparison. a log number never authorizes a membership decision.

## groups

### group state

the group context holds `im.group.v2` with the kind `group`, the log ID,
the read token, the title (at most 64 bytes, no control characters), the
admin rights, the switch `members_invite`, the roles by member key, and the
invitation records. a group state holds no write token, so a reader never
gets one from it.

| role | rights |
| --- | --- |
| owner | all: send, invite, remove, delete, grant, edit |
| admin | the admin rights; the default is all but grant |
| member | send, and invite when `members_invite` is on |
| reader | none |

a member that has invite, remove, or delete holds the manage token.

### rules of a commit

each member checks each commit before it merges it. the check uses only the
state before the commit and the MLS change, so each member gets the same
result. in this order:

1. the committer is in the roles.
2. the version, kind, and log do not change.
3. a direct chat takes only the one add of its setup, and the changes of
   its [device leaves](#rules-of-device-leaves).
4. an add needs invite. an added member is a `member`. the uses of the
   invitations go down by the number of adds, and no invitation with zero
   uses remains.
5. a removal needs remove and never removes the owner.
6. a leave needs no right. the owner leaves only as the last member.
7. the role keys equal the old keys plus the adds, minus the removals and
   the leaves.
8. another role change needs grant, and the new role has no right that the
   committer lacks. only the owner gives `owner`, and the old owner becomes
   `admin` in the same commit. one owner remains.
9. a change of the admin rights needs grant and adds no right that the
   committer lacks.
10. a new or ended invitation needs invite; so does a change of its uses. a
    new invitation names the committer, and has 1 use (`once`) or 1 to 1000
    uses (`link`). no rule reads a clock.
11. a change of the title or of `members_invite` needs edit; turning on
    `members_invite` also needs invite.
12. a change of the read token needs remove or invite. a group state has no
    write token, and only the group state may change among the context
    extensions.
13. at most 300 members, with any number of devices of each member.
14. a commit changes something. an empty commit needs no right, so a member
    could use it to win each epoch before a manager.

a commit with a return link has its own rule in place of all of these: the
[return of a person](#return-of-a-person).

a commit that breaks a rule is not merged, and the group stays in its
epoch.

### commit order

the first valid commit of an epoch in the log wins. an author appends its
commit and merges it only when it reads its own record as the first valid
commit of that epoch. else it drops the commit and shows "The group
changed; try again". when the reply of its append was lost, the author does
not know the number of its record. it then knows the commit by its bytes,
which are the same as the stored pending commit, and merges it at that
record. a second copy of it changes nothing.

### invitations and joining

an invitation record holds its ID, kind, uses, expiry, approval switch,
join box, and creator. the join secret is SHA-256 over
`im-invite-secret-v1`, one zero byte, and the invitation ID. each member
can compute it, but only a manager can fetch the requests, and only a code
holder can post one.

a one-time code admits once with no approval: its creator adds the request.
each request of a link waits until an owner, or an admin with `invite`,
approves it. a member with `invite` can make a link but not approve its
requests. a use is spent only by the accepted add commit; a waiting,
rejected, or repeated request spends none. each member refuses a commit
that spends a link use when its committer is not an approver, and a new
link record with no approval flag. a link record from before this rule
loads and syncs, but its requests wait for approval too. a used up,
revoked, or expired invitation closes its join box, and a joiner gets "This
invitation is used up or expired".

one profile has at most one open chat or join attempt for a group. a code
of a group that the profile is in, or waits for, opens that chat and posts
nothing, also when the code is expired. the attempt keeps its member key,
read token, and exact sealed request across retries and restarts; a post of
the same bytes and the same `answer_hash` into the same box gets the first
number from the server and is not stored twice (another hash gets
`conflict`). a manager that approves a request answers in its slot; the box
cursors of the client keep a request from a second approval, also in a
closed box.

the note and the request code. a note goes only with a link code: a
one-time code admits with no approval, so the client refuses a note for it
(`JoinProblem::NoNoteAtOnce`) and posts nothing. the optional `note` of a
join request follows the rules of a title (1 to 64 bytes, the character
rules of "own names"; a build before 2026-12-25 stores one above 32 bytes
as none); the joiner checks it before any post, and the approver stores
only a valid one. a note is not part of the group state. the request code
is the first 72 bits of SHA-256 over `im-request-code-v1`, one zero byte,
the group ID, and the signature key of the leaf in the key package; it is
shown as 12 symbols of the verification code. the joiner and the approver
both know its inputs, so they compare it on another channel.

the refusal. a manager that rejects a request writes a sealed refusal
through `Answer` into the answer slot of the request, with its `manage`
token. the refusal is `nonce (24 bytes)` and XChaCha20-Poly1305 over JSON
`{"version":1,"request":<SHA-256 of the key package>,"reason":"refused"}`.
the key is SHA-256 over `im-join-refusal-v1`, one zero byte, and the join
secret. the joiner opens the slot with its read token; a text that opens,
names its key package, and has version 1 is a refusal. `reason` is
`refused` (a manager refused; the joiner shows "Your request to join was
refused") or `full` (the group has no room; the joiner shows "This group is
full"). a refusal of an older build has no `reason` and reads as `refused`;
an older build skips the field.

the check before an add commit. a commit that adds a person or a device is
refused before it goes out, with `GroupProblem::Full` ("The group is full:
it has the most members it can take"), when the group would have more than
300 members, when the commit is over `MAX_ENVELOPE`, or when the welcome
with no tree is over `MAX_ANSWER`. nothing is pending then, and the epoch
stays. an approval shows the problem, and the request waits. the pass that
admits by one-time codes takes one request less until the commit fits, and
sends each request left out a refusal `full`; the group chat then shows
`Problem::GroupFull` ("This group is full"). a device add that does not fit
ends the move of that group to the device, and the group chat of the device
that made the add shows `Problem::GroupFull`. a refusal for a slot that has
an answer already gets `conflict` and is dropped. a welcome that gets
`conflict` or `invalid` on its first try (another device refused first, or
the request is gone) cannot reach the joiner, but its add commit merged:
the manager then commits a Remove of that person, and the members see the
usual "NAME was removed" line. a manager with no `remove` right leaves the
leaf. a `conflict` after a lost reply can be the own welcome, so it removes
nobody. a server without the feature `answers` gets no refusal. the joiner
of an attempt that ends by its time shows "The invitation ended with no
answer".

client payloads. a JSON payload that one client writes and another reads
(`App`, `SelfApp`, `JoinRequest`, `LinkRequest`, `GatewayGrant`, the
refusal, and the group and self extensions) has `version`, skips unknown
fields, and is refused when its version is not the one that the reader
knows. `LinkRequest` and `GatewayGrant` have `version: 1`; a grant with no
version (older profile) reads as 1. a chat record of an unknown `kind` or
of a higher version gives the history line "NAME sent a message from a
newer version; update the app"; a record of a known kind and version with
bad fields is dropped with no line.

the rule of growth. the skip of unknown fields holds only for a record that
a client reads and does not write back (`App`, `SelfApp`, `JoinRequest`,
`LinkRequest`, `GatewayGrant`, the refusal). the group extension
(`GroupState`, `InviteRecord`) and the self extension (`SelfState`,
`DeviceEntry`) are state that each member writes back in its next commit:
an older client would drop a field that it does not know. so a new field in
these structures raises their version, and an older client refuses the
state. the optional own-leaf name revision is a display-compatibility
exception described under own names; it does not change a peer's name field
or let it rewrite another person's leaf.

the welcome goes to the answer slot of the joiner as `IMW2`, the log number
of the add commit (8 bytes), the chain hash at that number (32 bytes), and
the MLS welcome. the joiner reads the group log from that number and starts
its hash chain there.

### the tree of a large group

a welcome that carries the ratchet tree grows about 358 bytes for each
device of the group ([load.md](load.md)). when the welcome with the tree is
over 180224 bytes (`MAX_ANSWER` less 4096, `tree_object::inline_limit`),
the committer makes the welcome again with no tree, and:

1. it seals the tree of the new epoch with a new random key of 32 bytes
   (XChaCha20-Poly1305, a random nonce for each part, the associated data
   `tnom-tree-v1`, the part number, and the part count, each 2 bytes) in
   parts that each fit a record.
2. after its commit merged, it makes a transfer log on the server of the
   group and appends the parts in order.
3. then the welcome goes, as `IMW3`: the log number (8 bytes), the chain
   hash (32 bytes), the sealed tree reference (170 bytes), and the MLS
   welcome. the tree reference is the transfer log (32), its read token
   (32), the key (32), the part count (2), and the SHA-256 of the sealed
   parts in order (32), sealed as `nonce (24 bytes)` and XChaCha20-Poly1305
   under SHA-256 over `tnom-tree-ref-v1`, one zero byte, and the join
   secret of the invitation, as a refusal is. the server sees the answer
   slot, but not the join secret, so it cannot read the key. a welcome to
   an own device goes in the self group, and a welcome to a
   [returned person](#the-answer) in its answer. both seal the whole
   record: there the secret is 32 zero bytes. a welcome to an answer slot
   with no invitation that the committer knows is dropped, and the group
   shows `Problem::GroupTooLarge`.
4. the joiner reads the parts, drops a copy of a part that a retried append
   left, checks the hash, opens the parts, and gives the tree to MLS, which
   checks it against the tree hash of the signed group info. a log that is
   gone (after 7 days), a refusal that a later try does not change
   (`unauthorized`, `invalid`, `expired`, `closed`), or a part that does
   not match ends the join with `Problem::GroupTreeMissing`; `quota`,
   `unavailable`, or a network error try again on a later pass.

a server with no `transfer-v1` cannot take the tree: the group then shows
`Problem::GroupTooLarge`. a direct chat never sends its tree apart.

### access records

the write token goes to each member with send or with the manage token; the
manage token goes to each member that holds it. a member gets them in an
access record: an MLS application message that names the receiver and holds
an HPKE record (X25519, HKDF-SHA256, ChaCha20-Poly1305, info
`im-access-v1`, the group ID as additional data) to the X25519 form of the
receiver's signature key. a receiver takes tokens only from a sender that
holds the manage token, only when the record names the current read token,
and only for its own rights. a record is sealed when it is sent, not when
it is queued, so it carries the tokens of that moment.

a welcome gives group membership before the access record gives the write
token. a member with SEND may queue text in this interval. the client keeps
it in encrypted storage and appends it only after the write token arrives;
a reader still cannot queue text.

### direct chat tokens

a direct chat has a write token for both persons and a manage token that
the creator holds, on each of its devices. when a commit of the chat
removes a leaf (a device of the creator or of the peer), the device that
holds the manage token rotates, but only when the peer named
`direct-access-v1` in its caps record. a commit removes a leaf when a
person has fewer leaves after it; the rekey of an adopt changes a leaf of
the maker and removes none, so it does not rotate. the rotation is
`rotate_tokens` with new write and manage tokens and the same read token
(old manage token first, then the new one; two refusals mean that another
device rotated first). the rotation is saved before the call. after the
commit merged, that device sends one `direct_access` record to each leaf of
the chat but itself and the removed leaves, in the epoch after the removal.
it is an MLS application message:
`{"kind":"direct_access","version":1,"to":<member id>,"sealed":<bytes>}`.
`sealed` is an access record (HPKE as in the access records above) over
`{read, write, manage}`: `write` always, `manage` only for a leaf of the
holder's own root. a receiver takes it only when `to` is its own leaf, the
sender is the creator of the chat, the version is 1, and `read` is the
current read token; it then sets its write token, and the manage token only
when the sender is its own person. a removed leaf holds no key of the new
epoch and gets no record, so it keeps only its old tokens, which the
service refuses.

an append of a text or of a device add that the service refuses with
`Unauthorized` waits for the new token and goes again after the record. an
older client of the peer names no `direct-access-v1`, so the chat does not
rotate and no record goes to it: it keeps write, and so does the removed
device. an older own device of the holder skips the kind and shows "NAME
sent a message from a newer version; update the app"; it reads the chat and
loses write in that chat until the next rotation: nothing sends a missed
`direct_access` record again, and its cursor has moved past it.

### removal, demotion, and leaving

when a member loses the write or manage token, the committer first calls
`rotate_tokens` with new write and manage tokens and the same read token.
then it appends the commit with the new write token, and after the merge it
sends access records to each member that needs the tokens. so a removed
member cannot append, and a flood at the rate limit cannot block the
removal. the read token stays, because a member that is offline would learn
a new one only from the log; a removed member cannot decrypt new records.

the commit is made and saved together with the new tokens, so a stop
between the steps loses neither. when the service refuses both the old and
the new manage token, another manager rotated first: the change is dropped
with "The group changed; try again", and the new tokens come in an access
record. when a rotated commit loses the race, the access records leave out
the members that it removed or demoted.

a leaving member appends its own remove proposal and deletes the group on
its device. another member with the write token commits it. when the leaver
held the manage token, the owner then rotates the write and manage tokens
and sends access records. a reader has no write token, so its entry stays
until a manager removes it.

### group events

each client makes system lines from the group log; they never go to the
server. after each merged commit, the client compares the old and the new
group state: a new member gives `X joined`, a member that left by its own
proposal `X left`, another gone member `X was removed`, a new role
`X is now ROLE`, a new title `title changed to T`, and new admin rights
`admin rights changed`. a [return](#return-of-a-person) gives one line,
`X came back with a recovery key. The old devices are removed`, and no
lines for its devices, also in a direct chat. `X` is the alias or the local
name, and the own member is `You`. the first state of a group (the create
or the join) and the own removal give no line. a line is stored in the
encrypted history; it is not unread, and search, selection, menus, and
deletion skip it.

### joining again

a former member can join again with a new invitation. it has a new member
key, and the client deletes the stored MLS group of the old membership with
the same group ID, when no open chat uses it.

### group messages

a text counts only from a member with send. group texts get no receipts.
each client keeps four past epochs, so a text sealed just before a commit
still opens.

### message deletion

`delete` is an application record with `version: 1`, the 32-byte
`message_id` of the text, its log number `seq` when the author knows it,
and a chain point. a client accepts it from the author of the message, or
from a group member with `delete`. in a direct chat each peer deletes only
its own messages. the client erases the text in its vault and shows
"message deleted". the author then removes the record on the server with
its record token; a manager uses the manage token.

a text that never left the outbox goes without a record. after an append
that got no reply, the deletion record still goes out, because the server
can have the text.

### hash chain and history checks

each group member keeps a chain over the log:
`h(n) = SHA-256(h(n-1) || n || digest(n))`, with `n` as 8 big-endian bytes
and `h(0)` as 32 zero bytes. every record counts: own, deleted, or
unreadable. a record whose payload does not match its digest counts as a
changed history. so does a deleted record that no deletion record names by
its `seq` when the fetch reaches the end of the log: an honest client
appends the deletion record before it removes the text, so a deleted record
with no such name was hidden by the server.

each group text and each deletion carries `chain`, the last chain point
that its author saw (`seq` and `hash`). a receiver compares it with its own
chain at that number. a difference, or a claim at or after the number of
the record itself, shows "group history differs between members" until the
person joins again. a client keeps the last 1024 points; it does not check
an older claim. only claims from members with send count. commits carry no
chain point: a server that shows different commits makes the MLS states
differ, so members cannot read each other.

when the oldest record on the server is newer than the cursor of a member,
the member missed records. its chain has a hole, so it shows "missed group
history" and stops history checks: it sends no claim and checks no claim,
and a welcome from it carries a zero chain point. a joiner with a zero
point also checks nothing. both still send, commit, and add, so that a
group whose manager was away keeps its management.

### own names

the leaf extension `im.member.v1` (type `0xF0A3`) keeps JSON with
`version: 1` and `name`, readable by deployed clients. updated writers add
optional `revision`, the positive MLS epoch of the edit. a nonempty name
has 1 to 128 bytes and follows the character rules of a title (a build
before 2026-12-26 skips a leaf with a name above 32 bytes: it shows the
older name of another device of the person, or no name). an empty name with
a revision is an explicit removal for updated readers.

for each root, the highest revision wins; legacy names have revision zero.
equal revisions keep the first leaf in MLS order. an own commit also
carries the current revision into its author leaf, so removing the device
that made the last edit does not uncover an older copy. revisions above the
current group epoch are ignored. new device packages preserve the selected
name and revision, including removals. old transfer offers omit optional
`own_name_revision`. no server or vault schema change is needed.

revision is advisory metadata on the author's own leaf: another person's
old client reads its name without rewriting that leaf. an old own-device
writer can drop the revision, so update own devices for consistent
ordering. an old receiver still chooses the first nonempty device leaf; it
needs a reader update to suppress a stale copy after removal. deployed
nonempty name display remains supported. experimental version-two records
from the earlier reset build still read; an explicit same-value Save
rewrites an own experimental record in version one. updated writers never
emit version two. that version stays reserved for those experimental
records and must not be reused for a different state format.

an update commit with `force_self_update` changes it and needs no right,
but it must change the raw bytes of the extension, so that an empty commit
cannot win an epoch. a name that breaks the rules shows as no name, and the
commit still counts for all members. the update keeps the signature key and
the credential of the leaf. other members show an own name only as a hint
after the alias or the local name.

## devices

stages 1 to 3a of more devices for one person; see the [design][devices].
stage 2 adds the link flow, the self group, and the transfer of direct
chats and groups to a new device. stage 3a adds the chats that a device
makes after the link, and the leave of a chat as a person. the sections
below also describe own data and device removal.

### device leaf

a device is one more MLS leaf of a person. the person is its root, the
signature key of the first leaf. the leaf extension `im.device.v1` (type
`0xF0A4`) holds JSON with `version`, `root` (32 bytes), and `signature`. in
version 1 the root signs the SHA-256 digest of the ASCII domain
`im-device-link-v1`, one zero byte, the MLS group ID, and the signature key
of the leaf. the group ID stops a copy into another chat. the credential
stays a `BasicCredential` with the key of the leaf.

version 2 also has `number` (a `u64`) and `kind` (`device` or `return`).
the root signs the SHA-256 digest of `im-device-link-v2`, one zero byte,
the group ID, the leaf key, the number in 8 bytes (big endian), and one
byte for the kind: 0 for `device`, 1 for `return`. the number of a new link
is the time in seconds, or the highest number of the present leaves of the
person in this chat plus one, if that is higher. a leaf with no link or
with version 1 has the number 0. two device links that the root signs in
the same second can have the same number. `return` is for a person that
lost all devices; it is legal only in the commit of a
[return](#return-of-a-person). a restored client writes a request with such
a link, and a member acts on it.

a client signs version 2 when each other writer of the chat named
`return-v1` ([caps record](#caps-record)), or when a leaf of the person has
a number already. else, and when it does not know the caps, it signs
version 1. the root signs a leaf in two places: the `link` event for a new
device, and the rekey of a leaf. the primary does not know the caps of a
chat that another device made, so its own leaf there gets version 1.

the caps can change between the link and the add, when a person on an older
client joins. so the primary looks again before it commits a package with a
link of version 2: the add waits until each other writer named `return-v1`,
unless a leaf of the person has a number already. a rekey chooses the
version and makes its commit in one step.

a leaf without the extension is its own root, so a chat that exists does
not change. a bad `im.device.v1` on any leaf refuses the whole commit or
welcome. a link is bad when it does not parse, has a version other than 1
or 2, is version 1 with a number or a kind, is version 2 without them,
names the leaf as its own root, or has an invalid signature.

### rules of device leaves

1. a device add needs a valid link of the kind `device`, and a leaf of the
   same root makes the commit. the one exception is the
   [return](#return-of-a-person). a device has no rights of its own; a role
   is by root.
1. in a group the root must be a person of the group. the rules let a
   reader add and remove its own leaves, but a reader has no write token,
   so it cannot append the commit.
1. a leaf may be removed by a leaf of its root, or by its own proposal. a
   removal of a leaf of another person is a removal of that person only
   when all its leaves go, and needs the right to remove.
1. at most 5 leaves for one root (`RuleError::Devices`), and at most 5000
   leaves in a group. `MAX_MEMBERS` stays 1000 and counts persons.
1. a device commit changes something, and it changes no group state other
   than `RequiredCapabilities`.
1. a Remove proposal from a sibling leaf of the same verified root counts
   as an own proposal, but only by reference. one commit of such proposals
   does not need the right to remove. a commit that changes the own leaf
   key to a new key of the same root is the rekey and is one add and one
   remove of that root (see "rekey of a leaf").
1. a commit does not add a leaf with a key that is in the tree before it,
   also when it removes that leaf. the device lost the secrets of its used
   key package, so such a commit would put the device out, and the devices
   would look the same.
1. the new leaf of a committer keeps its link. only a rekey changes it.

in a direct chat the old check "leaf 0 is the creator" is replaced. the
creator is one of the two persons, and the roots of the chat are exactly
those two persons, at most 5 leaves each. the reason: MLS reuses a blank
leaf slot, so the creator is not always at leaf 0. the rights of the
creator belong to any leaf whose root is the creator. the joiner may add
and remove its own leaves. the first welcome of a direct chat has only the
two first leaves.

a record is sealed to a root also when the root leaf has gone and a device
stays.

### return of a person

a member brings a person back that lost all devices (`bring_back`). one
commit replaces all leaves of that person by one new leaf. it works the
same in a direct chat and in a group, and it needs no right. the author and
each member use the same check (`judge_return`), which reads only the group
and the commit:

1. the new leaf has a valid link of the kind `return`.
1. the committer is another person, and in a group a member of it.
1. the person is present: it has a leaf before the commit, and in a group a
   role. a person that left or was removed does not come back.
1. the number of the link is higher than the number of each present leaf of
   the person. so a used or an older request does not work again. a leaf
   with no link, such as the first leaf of the person, has the number 0.
1. all old leaves of the person go. the commit adds one leaf only, and no
   leaf of another person goes.
1. the group state does not change: the role, the title, the tokens, and
   the invitations stay. an owner is the owner again.
1. the commit has only proposals of the committer, by value: the add, the
   removals, and the context change of the next point. it takes no waiting
   leave proposal, and no pre-shared key or other proposal.
1. when no leaf of the group has had a link yet, the commit must turn on
   the [device capability](#capabilities-of-the-group), and this is its
   only context change. when the capability is on, the commit has no
   context proposal. MLS refuses the change while a present leaf, also an
   old leaf of the lost person, does not list `im.device.v1`.
1. the leaf of the committer gets only a new encryption key: its signature
   key, name, link, and capabilities stay.

a commit with a return link that breaks a point is skipped as any bad
commit, also when the own root made it. the mark matters only in the commit
that adds the leaf. later the leaf is a normal leaf, and a join takes a
tree with it.

an old leaf of the person gets `ReplacedByReturn`, not the loss of a
removed device. it skips the record, drops its own waiting commit, and does
not ask the primary to bring it back. MLS does not let a removed leaf check
the secrets of the new epoch, so this leaf knows only that a member signed
the commit and that its own root signed the link.

#### the request

the person writes the request into the log of the chat with its old write
token. the record is plain: the magic `IMRQ`, then the key package of the
new leaf with its return link. the person has no leaf, so it cannot seal
the record; the server sees the root key of the person in this chat and the
time of the return. a request has at most 4096 bytes.

a member takes a request only from the log of its own chat (the link signs
the group ID), and only when the package has a good signature, a lifetime
that did not end, the cipher suite of the group, and a valid return link.
the person must be another person of the chat, and the number of the link
must be higher than the number of each present leaf of it. a member keeps
one request of each person, the one with the highest number, for 14 days
from the time of its record. it drops the request when the person is gone,
or when a return of the person merged and the request has no higher number
than the new leaf. a newer request stays and waits a new random time. an
older client skips the record as a bad one.

#### the wait and the commit

1. the member waits a random time of 0 to 10 seconds, so that not all
   members commit at the same time.
1. it reads the log again and checks the request again. then it commits, as
   the one pending commit of the chat.
1. the server order decides. after each merged commit, of any member, each
   request that is due waits a new random time, so that two lost persons do
   not make all members commit again at the same time. when another member
   made the return, the member drops the request and its own commit and
   sends no answer.

the commit waits while another writer of the chat did not name `return-v1`,
because its client would refuse the commit. the caps of the lost person do
not count: its clients are gone. it waits also while a leaf, also one of
the lost person, lists no `0xF0A4`, because MLS refuses the commit. the
client gives the name of the person that waits and the names of these
persons (`ChatView.return_waits`). after the last update each member waits
a new random time.

a reader, and a member whose chat is lost or closes, does nothing. a member
that cannot make the return (MLS refuses the package, or the tree of a
large group needs a transfer log and the member has no server access) drops
the request and leaves it to the others.

#### the answer

after its commit merged, the member writes the answer into the log of the
chat: the magic `IMRA`, the 32 bytes of the new leaf, and JSON that is
sealed to that leaf as an access record is:

| field | content |
| --- | --- |
| `welcome` | the welcome record, `IMW2`, or `IMW3` for a [large group](#the-tree-of-a-large-group) with a tree secret of 32 zero bytes |
| `access` | the write token of now, and the manage token when the person may hold it; a person with no right to write gets 32 zero bytes |
| `caps` | the caps names of each other person, or nothing when they do not fit the record |

the answer is stored together with the merge, so a stop of the program does
not lose it. when the new leaf is gone before the answer goes out, the
answer is dropped. an answer with `IMW3` goes after the upload of the tree.
only the new leaf opens an answer; each other client skips it.

the lost devices know the tokens of the chat. so each member that holds the
manage token rotates them after the return, as after a removed device; the
server takes the first rotation. the new leaf gets the new tokens by the
normal access record, which comes after its commit. in a direct chat this
does not look at the caps of the returned person, because they are of the
lost client. when the lost person was the only holder of the manage token,
the tokens stay until that person rotates them (below).

the restored client (`client/comeback.rs`) does this for each chat, and an
error of one chat or server stops no other:

- it writes a request in the first pass that reaches the server, again
  after 7 days with no answer, and at once after a bad answer, but at most
  3 in 24 hours. a clock that went back counts as 7 days. each request has
  a new leaf and a higher number. it is stored before it is sent; after a
  lost reply the client finds its bytes in the log and does not send it
  again.
- it reads the log from its first request. a bad answer is skipped: the
  seal or the welcome does not open, or the group has another ID, another
  log, another peer, or no place for the person. the next answer in the log
  can be good.
- a server that takes no request gives the state "needs an invitation": the
  write token is old, or the person was a reader with no write token. a
  rotation does not change the read token, so a refused read means that the
  log is gone.
- after the join it first gives its leaf a new key with a number above each
  own request, when a lower one than the last was answered. so no other
  member can act on the rest. then it rotates the tokens when no other
  person can hold the manage token, and commits the own name of the
  archive, as the request has no name. the rotation still comes when this
  work needs more than 14 days; the new key and the name do not.
- the rotation is at once in a direct chat and in a group of two persons.
  in another group it waits for the first MLS record that opens and whose
  sender is a person that did not make the welcome (the signer of its group
  info). the sender must be a member that the archive knows, if it knows
  one: the maker of a false group can add a new person of its own. a group
  of two persons that had more members in the archive waits too, as the
  maker can hide the others.
- until that proof each other start of new tokens that no person asked for
  waits too: after a leave, after a removed device, after the return of
  another person, and with the removal of a person whose welcome was
  refused. they give one rotation after the proof. a change that the person
  asks for, such as the removal of a member or of an own device, rotates at
  once.
- until the proof the chat also goes to no other own device: no offer, no
  add commit, and no root event. this holds for a new device and for one
  that lost the chat. the device would get the tokens, and it does not know
  that the group has no proof. the transfer waits, and goes on after the
  proof. a chat that waits again, as its group was false, has no proof
  either. a lost chat makes no offer and no add commit. when it was offered
  before the loss, the primary still takes the leaf and the key package,
  keeps the package, and adds the device after the return.
- limit: the client looks for the proof as long as it keeps the return. for
  a person that holds the manage token, in the chat or in the copy of the
  keys, that is until the proof. for each other person the return ends
  after 14 days, and then the chat goes to the other own devices with no
  proof.
- a chat that the person left on another own device waits for the answer
  and for the proof too: this client leaves in the real group. it makes no
  new request for such a chat, and it waits only while one of its requests
  is less than 14 days old. then it deletes a chat with no answer, and
  leaves a group with no proof as usual.
- when a return for another own request takes the leaf before that, the
  client joins again with the answer to that request, with the newest
  tokens of the chat, and the chat goes on.
- when 3 MLS records after the join do not open before the proof, the
  welcome was of a false group. a record of the maker that opens does not
  end the count, as the maker can write in a false group too. with no proof
  to wait for (a direct chat, two persons), the first record that opens
  ends it. a record counts only when the real group must have other keys:
  it is a private message of this group, its clear epoch is not below the
  epoch of the join, and the group has other keys for that epoch or did not
  reach it. so a repeated record, a text of an epoch whose keys MLS
  dropped, and a commit of an epoch that is over do not count, and nothing
  counts after a removal of the person. the client then reads the log again
  from the answer that it joined with, for a real answer to the same
  request, and makes a new request. the write token of the copy goes first;
  when the log refuses it, the one of the false answer. the tokens that are
  left stay until the return ends: when the server refuses the manage token
  of a rotation, the client tries the other one.

an old device of the person that reads the commit of the return stops in
that chat with the problem `Replaced`: it drops its commit, its rotation,
its return, and its waiting records, and sends nothing in the chat again. a
restored client is such a device too, when a later restore of the same file
came back after it: the last restore stays.

### removal of a device

- any own device removes another own device, also the primary, after the
  profile password. in the self group it commits one Remove of that leaf
  and the new device list; nothing else, and never its own leaf. when the
  removed leaf is the primary, the committer becomes the primary. only the
  primary adds a device.
- each own device tells the others its leaf in each chat by the self event
  `leaves` (the whole list), again when the device list changes.
- after its self group commit, the remover takes from each chat each leaf
  of the own root that no staying device named: by the group rules in a
  group, as a device change in a direct chat. it does not wait for any
  device; a live device that did not tell its leaves yet goes from that
  chat. a device that sees such a commit marks the chat lost, commits and
  sends nothing in it, and sends the self event `lost` with the group ID
  once. its waiting records of that chat go, because they are sealed to an
  epoch that it left: a waiting text shows as failed; a waiting erase of a
  record stays, because it is not sealed. the primary, when it holds the
  root of that chat, starts a new transfer of it to that device (a new join
  at the current epoch); the device replaces the MLS group and keeps the
  chat record, history, own data, the mark that the history differs, and
  the verification when the peer key is the same. a message of the epochs
  between the loss and the return is not readable by the returned device.
- the primary itself can lose a chat: a remover that is not the primary
  takes a leaf of the primary that the primary did not tell yet. no device
  adds the primary again, so it sends no `lost`, and its chat line says to
  leave the chat and ask a member for a new add.
- a chat that is lost for good (lost on the primary, or a return whose join
  fails, so that the chat stays lost) drops each waiting record of the chat
  from the outbox, the deletions too: they cannot go, and they count
  against the outbox limit.
- the primary drops each transfer to a device that is not in the device
  list: a removed device gets no add.
- each own device takes a `leaf` self event from another own device as a
  binding of a leaf to a group, not only from the primary.
- the remover rotates the self log tokens when it holds the manage token:
  `rotate_tokens` with new write and manage tokens and the same read token,
  before the append of the commit (the old manage token first, then the new
  one; both refused means another device rotated first, and the commit is
  dropped). it then sends the self event `tokens` with the write and manage
  tokens in the new epoch. the primary gives a `tokens` event once to each
  listed device that has not had it, in a settled epoch (also to devices
  linked before this change). a device that takes `tokens` sets them and
  drops its own waiting `tokens`. a remover marks its rotation as unsent
  (stored) until its own `tokens` record is in the log; while the mark is
  set, it skips each `tokens` record of another device, also after a final
  refusal of its commit, and keeps the newest of them (by seq, stored). a
  rotation needs the manage token of the remover, so another device can
  hold newer tokens only when the own `tokens` record went in but its reply
  was lost: that device read the record and rotated after it. then the
  service refuses the next append of the own `tokens` with `Unauthorized`,
  and the remover takes the kept tokens, drops its own waiting `tokens`,
  and takes the seq of the kept record as its own; the other waiting events
  go with the new write token. an own `tokens` record that the service
  takes drops the kept record, which is older. after an own `tokens` record
  is in the log, a device skips each `tokens` record of a lower seq. an
  append that gets `Unauthorized` with no kept record stays in the self
  outbox and waits for the new tokens.
- a removal by a device that holds the manage token of a group rotates the
  write and manage tokens of the group in the same commit (see
  [removal, demotion, and leaving](#removal-demotion-and-leaving)); else
  the owner of the group rotates them when it reads a commit that takes a
  leaf of a person that stays. a direct chat rotates its tokens (see
  [direct chat tokens](#direct-chat-tokens)) when both persons named
  `direct-access-v1` in their caps records; else it has no rotation, and
  the removed device keeps the write token of the chat.
- the removed device sees that it is not in the self group and stops its
  sync.

### link code

the text code of a link is `tnom:` and the [code envelope](#code-envelope)
of these bytes, in this order. the code is at most 4096 characters and has
no other form.

| bytes | field |
| --- | --- |
| 8 | magic `IMLNK005` |
| 8 | expiry, seconds, big-endian |
| 32 | server pin |
| 32 | join box log ID |
| 32 | write token of the join box |
| 32 | link secret |
| 32 | self group leaf (signature key) of D1 |
| 2 | endpoint length, big-endian, 1 to 1024 |
| n | endpoint, UTF-8 |

a code lives 10 minutes. a reader refuses an expired code, a code that
expires later than 10 minutes plus 5 minutes of clock skew, and a code with
bytes left over. a code with an old magic (`IMLNK001` to `IMLNK004`) is
from an older version: the link reader refuses it with "This code is from
an older version; ask for a new code". the contact code reader refuses each
link magic as unsupported (older). a link magic of the stem `IMLNK` with a
number above `IMLNK005` is from a newer version: the reader refuses it with
"This code is from a newer version; update the app". an older build does
not know `IMLNK005`: it refuses such a code as invalid.

a link code makes no log and costs no chat token. D2 needs no secret to
start: it posts its request with an `answer_hash` and reads the reply from
its answer slot in the join box (see "link request and reply").

### link request and reply

D2 posts one sealed request to the join box. the key is SHA-256 of the
ASCII `im-link-request-v1`, one zero byte, and the link secret. the cipher
is XChaCha20-Poly1305 with a random 24-byte nonce in front of the
ciphertext. the plain text is JSON with `key_package` (the self group key
package of D2), `name` (a device name), and `reply_key` (a one-time HPKE
public key of D2, X25519, 32 bytes). D2 makes a random read token, saves
it, and posts the request with `answer_hash` set to SHA-256 of that token;
a post sent again has the same bytes and the same hash and gets the first
number. D1 writes the reply with `Answer` to the slot of the request
(`join_box` and `number`) after its commit is in the self log; D2 reads it
with `FetchAnswer` and its read token. the box may be closed by then: it
keeps the answer. only a holder of the code can make a request, and only D2
can read the answer. both devices need the server feature `answers`; else
the client shows the upgrade problem.

both devices show the same string of 6 digits ("123 456"): the first 4
bytes of SHA-256 of `im-link-sas-v1`, one zero byte, the link secret, the
leaf of D1, the leaf of D2, and `reply_key`, as a number modulo 1000000.
the person compares the strings and confirms on D1. D1 rejects a request
when the person says no, and a waiting D2 can then try again with a new
code.

after the confirm D1 commits D2 into the self group. the reply has two
layers. the inner layer is HPKE single-shot (DHKEM X25519, HKDF-SHA256,
ChaCha20-Poly1305) to `reply_key`, with info `im-link-reply-v2` and the
leaf of D2 as aad. the outer layer is XChaCha20-Poly1305 with the key from
`im-link-reply-v1`, one zero byte, and the link secret. so a holder of the
code (secret) cannot open the reply: it needs the private key that stays on
D2. the inner plain text is, in this order:

| bytes | field |
| --- | --- |
| 32 | self log ID |
| 32 | read token of the self log |
| 32 | write token of the self log |
| 4 | length n of the gateway list, big-endian, at most 65536 |
| n | gateway list, JSON |
| rest | the MLS welcome |

the gateway list is a JSON array of 1 or more grants. a grant has
`endpoint`, `pin`, `name`, and the secrets `registration` and `enrollment`
(each one can be missing). the first entry is the first gateway of D1 (the
lowest ID), and its pin is the pin of the code; D2 refuses a reply whose
first pin is another. the other entries follow in the order of the IDs. D1
leaves out a gateway for which it has no secret. no chat token is in a
reply: a token is never on two devices, so D2 issues its own stock at its
first need. the tokens of the self log and the secrets are in the sealed
reply, so the join box and the server do not see them. D2 adds each gateway
that it does not know and keeps a secret as its own only if it has none for
that gateway; a device never replaces a registration that it holds. D1
gives both secrets when it holds both: a log that an enrollment paid takes
a join box only with the enrollment.

### self group

the self group is an MLS group of the devices of one person, in its own
log. the group context extension `im.self.v1` (type `0xF0A5`) holds JSON
with `version: 1`, `devices` (1 to 5 entries with `leaf`, `name`, and
`added_at`), and `primary` (a leaf of the list). only the primary commits.
each leaf lists only `im.self.v1` in its capabilities, so MLS refuses a
chat key package in the self group.

D1 makes the self group at its first `/device link`. after the join, the
devices exchange events as application records of the self group. each
event is JSON with `kind` and `version: 1`. these kinds exist:

1. `offer`, from D1: `to` (leaf of D2) and the chat: group ID, kind, log
   with tokens, manage token, root, peer, creator, label, `own_name`,
   optional `own_name_revision`, and `gateway` (`endpoint` and `pin` of the
   gateway of the log; it is missing for the first gateway). D2 finds the
   gateway by its pin or adds it with no secret.
1. `leaf`, from D2: `gid` and `leaf`, the new leaf key for the chat.
1. `link`, from D1: `to`, `gid`, and `link`, the `im.device.v1` binding
   signed by the root.
1. `package`, from D2: `gid` and `package`, the key package of the leaf.
1. `welcome`, from D1: `to`, `gid`, `payload` (the welcome as a reply log
   record), `access` (the current write and manage tokens), and `caps` (the
   names that each other person gave in its caps record, as a list of pairs
   of person and names; it is missing when empty). the new device cannot
   read the old caps records, so it takes these names; a person with no
   entry gets `devices-v1`. an old build drops a `welcome` that has `caps`,
   as it drops an `offer` with a `gateway`.
1. `root`, from a device that made a chat and is not the primary: `chat`
   (the same fields as in `offer`) and `secret` (the private key of the
   root signer of the chat). it goes to the primary.
1. `adopt`, from the primary: `to` (leaf of the maker), `gid`, and
   `package` (the key package of the primary for the chat). the primary
   also sends its own link in the chat, as in `link`.
1. `rooted`, from the primary: `to` (leaf of the maker) and `gid`. the
   primary joined the chat and holds the root.
1. `left`, from a device that left the chat as a person: `gid`.
1. `gateway`, from any device after a redeem of a voucher on a gateway:
   `grant` (the grant of the link reply). each other device adds the
   gateway and takes the registration and the enrollment secret that it
   does not hold. it goes only when the person has two or more devices. an
   old build ignores this kind, because it cannot read the event.
1. `data`, from any device: the own data of one chat (stage 3b). `gid`, and
   only the fields that changed: `aliases` (a list of pairs of member and
   name; a null name removes the alias), `label` (the chat name, or null to
   remove it), `verified` (`own`, `peer`, and `at` of a compared direct
   chat, or null), `checked` (a list of pairs of member and time of a
   compared group member; a null time removes the mark), and `read` (the
   log seq up to which the person read the chat). for each value, a device
   keeps the self log seq of the record that set it and takes a value only
   from a later record, so the order of the log decides and no clock of a
   device does. `read` only moves the marker forward, and a device that
   takes a `read` sends no echo of it. `verified` applies only when `own`
   is the root of the chat and `peer` the current peer with no candidate
   key. an alias or a `checked` mark of a member that this device has not
   seen in the group yet is kept (at most 1024 for each list), because the
   member ID is its key and the add can come later. a record goes to the
   open chat of its group ID, not to a closed chat of a removal. a record
   for a chat that is not on the device waits (at most 512 records) until
   the chat comes; a record for a chat that this device deleted is dropped
   (the device keeps the last 256 such group IDs), and a `left` drops the
   waiting records of its chat. an old build ignores this kind.

1. `note`, from any device: `id`, `text` (at most the limit of a chat
   text), and `at`, a note of the person to self (saved messages). each
   other own device puts it into its local chat "Saved messages", as an own
   text; a note with an ID that the chat has is skipped. a note whose event
   would not fit a record is refused at the send ("message limit"), and an
   old build ignores both kinds.
1. `note_deleted`, from any device: `id`; each other own device erases the
   text of that note.
1. `history_ask`, from any device to the primary: `again` (true when the
   person asked: "Get older messages"; missing is false). the primary gives
   the history once to each other own device by itself, when each chat went
   to it (`history_done`). a device with a moved chat and no history on the
   way also asks once by itself, so a device that an old build ran when the
   `history` event came still gets it. an ask with `again` replaces a
   transfer to that device that did not end; an ask without it waits for a
   running one. the primary answers when the server of the self group names
   `transfer-v1`, and makes no transfer when no entry moves.
1. `history`, from the primary to the device that asked: `to`, `log`,
   `read`, and `manage` (the transfer log and its tokens; the device gets
   no write token), `key` (32 random bytes), and `chats` (pairs of group ID
   and the count of entries that move).
1. `backup_key`, from the primary to each other own device: `archive` (the
   archive key, 32 bytes) and `id` (the key ID, 8 bytes) of the
   [archive of a profile](storage.md#archive-of-a-profile). it goes once to
   each listed device, after the self group commit that added it, and again
   after a new recovery key. it never holds the recovery key or the key of
   the roots. an old build ignores it.
1. `key_copy`, from the primary to each other own device: `copy`, the
   sealed [copy of the keys](storage.md#the-copy-of-the-keys) with `id`
   (the key ID), `at`, and `sealed`. it goes after each change of the copy,
   and after each `backup_key`. a device keeps the copy with the highest
   `at` and cannot open it; a copy of another key ID is skipped. an old
   build ignores it.
1. `backup_ask`, from a device with no archive key to the primary: no
   fields. each device sends it once, when it runs a build that knows these
   events. the primary then gives `backup_key` again, as an old build
   dropped it.
1. `backup_made`, from any device: `id` (the key ID) and `at` (the time in
   seconds). this device wrote an archive; the others do not remind the
   person for a week. a record of another key ID is skipped, and a time in
   the future counts as now.

the primary uploads the history to the transfer log in parts. a record is
the part number (8 bytes, big endian, from 1) and the sealed part: a random
nonce of 24 bytes and the XChaCha20-Poly1305 ciphertext under `key`, with
the associated data `tnom-history-v1` and the part number (8 bytes, big
endian). the plain part is JSON of at most 120 KiB: `gid`, `entries` (the
history entries of one chat, the oldest first), and `last` (true in the
last part of the transfer). an entry moves with its log seq, time, sender,
and delivery state; the local lines of the primary (the moved line, a
newer-version line, a local line) and deleted entries do not move. an entry
whose JSON does not fit half a part (a text of control characters can grow
six times in JSON) moves with the text "(a message too large to move)". the
device puts each entry after the entries of the history that it has
already, so a second transfer after a part of an old one keeps the order. a
group ID moves once, from the open chat when a closed chat of a removal
shares it. saved messages move under the group ID of the self group, and
the device puts them into its saved chat (it makes the chat when it has
none). a lost reply of an append can store a part twice; the device applies
each part number once. the primary uploads at most 32 parts in one sync
pass, and a `quota` reply waits for a later pass.

an `offer` (and a `root`) also carries the own data of its chat: `aliases`
(pairs of member and name), `verified`, `checked` (pairs of member and
time), and `read_seq`. each is missing when empty, so an old build reads
the offer. the new device applies them with the checks of `data` and keeps
no seq for them, so each later `data` record wins.

a profile of before stage 3b sends its own data once, after the update,
when the person has two or more devices: one or more `data` records for
each chat with only the values that this device holds and no removal, and
each record at most 16 KiB of JSON. so the first sync of one device cannot
erase the values of another. `own.data_sent` in the state marks that it is
done; a profile made after stage 3b starts with it set.

the order for one chat is `offer`, `leaf`, `link`, `package`, then the Add
commit, then `welcome`. the link of a leaf needs the leaf key first, so D2
sends the leaf key, D1 signs the link, and D2 sends the key package. the
`welcome` carries the tokens of the moment of the add, because the tokens
in the offer can be older after a rotation. later rotations reach D2 by
access records sealed to its leaf.

D1 commits one add at a time and waits a random time of 5 to 60 seconds
between two adds. it makes an add only when the chat is ready for devices.
a group reader gets no offer until its role gives `send`. a chat that the
primary makes after the link starts a transfer for each other device at the
next sync, when the chat is ready. a transfer ends when the service refuses
the add for good, or when the chat is closed.

a chat that a device M makes, and M is not the primary, goes by the adopt
order. M is the maker.

1. M sends `root` to the primary. the root signs the links of all leaves of
   the person in the chat. while the primary is offline the event waits in
   the self outbox, and M keeps the root and sends in the chat.
1. the primary sends `adopt` with its key package. it signs its own link
   with the root that it got.
1. M adds the primary into the chat at once. this add has no pause: it is
   one add, not a series.
1. the primary joins and sends `rooted`. then the primary brings the other
   devices by the stage 2 flow and skips M.
1. M changes the signature key of its own leaf (see below) and erases the
   root after the merge of that commit. a person stays in the chat while
   any leaf of its root is there.

version skew. an old build reads no `offer` or `root` that has a `gateway`
field: the parse fails and the build drops the event. so an old linked
device never gets the offer of a chat on a second gateway. the primary
sends an offer once, so after the device upgrades the chat does not come
until the offer is sent again (there is no re-offer yet). a new device M
that is not the primary and makes a chat on a second gateway sends `root`
to an old primary; the primary drops it, and the adopt stays at the step
`RootSent`.

if M deletes or leaves the chat before the primary joined, the primary
drops the arrival and the root and makes no leaf.

### rekey of a leaf

the commit `rekey_leaf` is an update commit that changes the signature key
of the own leaf to a new key that is bound to the same root by a new
`im.device.v1` link of the kind `device`, with a number that is not lower
than the number of the old leaf. each receiver checks the kind and the
number. so a leaf that came by a [return](#return-of-a-person) is a normal
device leaf after its rekey, and the used request stays without effect. the
commit has no proposals. a receiver accepts it only as one device add and
one remove of the same root, with the same capabilities and extensions,
apart from the link. it shows no device line in the chat. a peer that
commits in the same epoch wins; M keeps the root and makes the rekey again.
M erases the root at the merge, so a restart before the merge still has the
root. a rekey is refused while proposals wait.

### leave as a person

a device that leaves a chat as a person uses `leave_all`: it appends one
Remove proposal for each own leaf, its own leaf first, then sends the self
event `left`, then deletes the chat. in a direct chat it sends `App::Left`
as before, and the other devices delete the chat at `left` with no record.

each other own device hides the group chat at `left` (`departing`). a
departing chat sends nothing. in each new epoch the device proposes a
Remove for each own leaf that has no waiting Remove. it deletes the chat
when its leaf is gone. so the person is gone at the end, also when a
manager commits only a part of the proposals.

### capabilities of the group

the first device add puts `0xF0A4` into `RequiredCapabilities` of the group
context, in a group and in a direct chat. then MLS refuses the key package
of a client that does not list `im.device.v1`, and the inviter sees an
error. each member checks that the extensions of a device commit are the
expected ones.

a leaf made before this change lists no `0xF0A4`, so MLS refuses the first
device add while such a leaf stays. stage 2 lets a client update the
capabilities of its own leaf, with the same signature key and link.

### keys record

a client with a registration on the gateway of a chat sends one `App`
record to each ready chat on it (a direct chat, and a group in which it can
write): `{"kind":"keys","version":1,"list":<signed key list>}`. the list is
the one that the client holds, in the form of `token_keys`. it sends a list
once for each counter (`keys_sent` of the chat); a new person in a group
gets it again, as with caps. an old client skips the record, as it skips
`caps`. a client skips a record with a version other than 1, from its own
root, or from a person who is not a member.

a receiver with a registration on the gateway of the chat takes the list
with these rules; another receiver ignores it:

1. a list whose signature does not verify with the pin: ignored.
2. the same counter as the held list: the same keys are ignored, other keys
   are a split.
3. a lower counter than the held list: ignored.
4. else the list is kept as `told` (the greatest counter), and the next
   sync reads the list of the gateway. one counter with other keys than the
   held `told` is a split. when the gateway shows the list, the told list
   goes; a counter lower than `told`, or the same counter with other keys,
   is a split.

a halted gateway ignores a told list. a split keeps both lists and the
problem in the halt record. the record names the chat when a told list
found the split. when the list of the gateway found it, against the held
list or a held `told` list, the record names no chat.

### caps record

an updated client sends one `App` record to each ready chat:
`{"kind":"caps","version":1,"caps":["devices-v1","access-v1","direct-access-v1","return-v1"]}`.
an old client skips it, as it skips `left`. a client skips a record with a
version other than 1, more than 16 names, or a name over 32 bytes. caps
from the own root are ignored.

one rule serves each chat feature: a feature is on in a chat when each
other writer of the chat named it in its caps record (`chat_has`). a client
keeps the names of each person and does not drop a name that it does not
know. the caps of a chat are kept per person, and the last caps record of a
person wins: with own devices on mixed builds, an updated device can name
`direct-access-v1` for the person, and then an older device of that person
(on either side) loses write in the chat when it rotates. the names of this
version are `devices-v1`, `access-v1`, `direct-access-v1` (the
[direct chat tokens](#direct-chat-tokens)), and `return-v1` (the client
reads a [device link](#device-leaf) of version 2). a client with no
`return-v1` refuses a commit with such a link and reads nothing after it.
the rule does not see two such clients: a group reader, and an older device
of a person (also an own one) whose newer device named `return-v1`. a
feature that needs more (`devices-v1` also needs the leaf capability below)
states it.

the record goes again after a commit adds a new person to a group, because
a new member cannot read older epochs. it also goes again when this build
has a name that the last record of the chat did not have (`caps_names`,
empty in a state of an older build), so an existing chat learns
`direct-access-v1` and `return-v1` after an update. a chat is ready for
devices when each other writer of it sent caps with `devices-v1` and each
leaf lists `0xF0A4` in its MLS capabilities.

a leaf made before stage 1 lists no `0xF0A4`, so MLS refuses the first
device add. a writer with such a leaf sends a commit next to its caps
record: no proposals, and an update path whose leaf keeps the signature key
and the leaf extensions and gets the capabilities of this version. both
rule sets accept that commit from each person. in a direct chat it merges
as an own group commit does: only when the client reads it as the first
valid commit of its epoch; a lost one is made again.

a group reader has no write token, so it cannot append a device commit, a
caps record, or this update. it keeps one leaf in the group, and its other
devices do not join that group until it becomes a writer. for a reader,
`0xF0A4` in its MLS leaf capabilities is the only signal, so a reader with
an old leaf blocks devices in that group.

### access asks

a member with no access on a gateway asks one person of the chat for a
right there, with five `App` records. each is version 1; a client skips
another version, and an old client skips the kinds, as it skips `caps`. a
person is a root: `from` is the root of the sending leaf, and `to` names a
root. a client asks or offers only to a person who named `access-v1` in its
caps record; else the call fails at once with "This member's app cannot
give access yet".

- ask:
  `{"kind":"access_ask","version":1,"id":<32 bytes>,"to":<root>,"pin":<32 bytes or null>,"reply_key":<32 bytes>}`.
  `id` is random. `reply_key` is a fresh X25519 public key; its private key
  (`AskSecret`) stays on the asking device. `pin` names the gateway of the
  right; `null` is the gateway of the chat.
- offer:
  `{"kind":"access_offer","version":1,"to":<root>,"pin":<32 bytes or null>}`.
  a member with a registration on that gateway offers a right. the client
  of `to` shows it as an ask to make; a yes sends an `access_ask` with a
  fresh key, so each grant answers an ask. a no sends nothing.
- grant:
  `{"kind":"access_grant","version":1,"ask":<id>,"to":<root of the asker>,"sealed":<bytes>}`.
  `sealed` is HPKE (DHKEM X25519, HKDF-SHA256, ChaCha20-Poly1305, the
  config of the link reply) to `reply_key`, info `im-access-grant-v1`, aad
  the leaf key of the device that sent the ask. the plain text is
  `AccessRight::encode_bytes` of a right with a life of 7 days
  (`GRANT_LIFE`). at most 2048 bytes.
- refuse:
  `{"kind":"access_refuse","version":1,"ask":<id>,"to":<root of the asker>}`.
- cancel: `{"kind":"access_cancel","version":1,"ask":<id>}`, from the
  asker.

rules of a receiver:

1. a record of a sender that is not a person of the chat is skipped. a
   client keeps an ask only when it asked (its own root) or when it is
   asked; the asks of other persons are skipped. an ask with a known `id`,
   to the sender itself, to a person who is not in the chat, or of a person
   who holds an open ask in the chat is skipped. a chat keeps at most 64
   asks; the oldest ended one goes first, and an own ask with its key or a
   grant that waits never goes.
2. an offer counts only to this person, and only one open offer of each
   person is kept.
3. a grant or a refuse counts only from the asked person (`to` of the ask)
   and to the asker (`from` of the ask). a cancel counts only from the
   asker. the first of them in the log ends the ask; a later one changes
   nothing.
4. a grant is opened only on the device that holds the key of the ask. the
   device checks that the right names the gateway that the ask named, then
   redeems it, and the key goes. another device, also another device of the
   asker, ends the ask and keeps nothing of the grant. the redeem runs
   after the outbox in a sync, so a grant that fails stops no record. a
   lost reply or a gateway that is down keeps the grant for the next sync,
   until the end of the right, and at most 14 days after the ask; each
   other failure, and that end, drops the grant and the key.
5. an ask ends with a grant, a refuse, a cancel, 7 days (`ASK_LIFE`) after
   it was made (the time of the record in the log, on each side: the asker
   takes it when it reads its own record), or when the asker or the asked
   person is no longer a person of the chat. a person holds one open ask in
   a chat; after its end it can ask again, also another member. a client
   refuses at once an ask for a gateway where its profile has a
   registration ("You already have access to this server"), so that no
   grant spends an invitation for nothing.

two devices of one person: each device of the asked person keeps the ask,
because the ask names the root. a device knows that another own device
answered when a grant or a refuse comes from its own root. the first answer
in the log wins. a device that sees such an answer ends the ask; an own
answer that it did not send yet (no append try) goes out of the outbox, and
the right of a dropped grant goes back to the kept rights. two answers that
both went out reach the log; the asker takes the first, and the right of
the second is lost.

the grant and a restart: the client saves the right (with the ID of the
ask) and the grant in the outbox in one transaction, before it sends
`make_right`. the grant goes out only after the gateway holds the right;
after a restart the next sync sends `make_right` again with the same hash
(a `conflict` is the own right). the record of the grant is sealed once and
kept, so each try sends the same bytes. the right leaves the profile in the
transaction that takes the sent grant out of the outbox. a grant reuses a
kept right of the grant life only when at least half of its life is left;
else it makes a new right.

a grant spends one invitation. with no invite token in the stock and a
`balance` of 0, a yes is refused at once ("You have no invitations left on
this server now") and nothing waits in the outbox. a `make_right` that
fails for good (a refusal other than `unavailable`, or a client problem)
drops the grant and its right, opens the ask again, and shows the problem
in the chat. a network failure keeps the grant for the next sync; only the
grant waits, and the other records of the chat go.

## links and references

- [project](../PROJECT.md)
- [groups design][groups]
- [devices design][devices]
- [ADR 0004](adr/0004-identity-and-log-for-each-chat.md)
- [storage contract](storage.md)
- [threat model](threat-model.md)
- [MLS specification](https://www.rfc-editor.org/rfc/rfc9420)

[groups]: superpowers/specs/2026-11-03-groups-design.md
[devices]: superpowers/specs/2026-11-10-multi-device-design.md
