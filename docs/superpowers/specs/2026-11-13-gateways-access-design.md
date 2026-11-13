# gateways step 1: access, limits, and profile state

## status

owner decisions of 2026-11-13, from a design discussion. this document
refines [the gateways design][gateways] for step 1 of its work order. it
is the input of a plan; no code exists yet.

## intent

a person who gets one invitation from a friend must be able to use a
gateway at once: make chats and invite others, with no server code. the
gateway must stay up when one person is hostile: one client must not
fill the storage of the gateway. the gateway must not learn which chats
belong to one person.

the owner said the reason of the limit plainly: with a limit for the
whole server only, an attacker takes the server down with his own
client.

## goals

- access by invitation, with no server code and no manual step;
- a limit of live chats for each registration, enforced by the gateway;
- registrations that the gateway cannot link to each other, to the
  person who invited, or to the chats they make;
- a bound on the growth of registrations, so a hostile person cannot
  make them without end;
- aggregate statistics for the operator, with no data about persons;
- a profile with several gateways, each chat on one of them;
- a group join that carries a typed own name and a request code;
- a project document that names the standard behind each design choice.

## non-goals

- a web panel, notifications to mail or messengers, or a metrics
  endpoint;
- automatic actions of the server on its limits;
- payments in the protocol; a blockchain;
- moving a chat between gateways, replication, backup (later steps);
- temporary contact from a group (step 3 of the gateways design).

## anti-goals

- any per-person record that links chats, registrations, or the tree of
  invitations;
- different limits for different persons on one gateway: a separate
  token key would mark a small group of persons;
- a shared secret in each invitation (today's enrollment secret).

## decisions of the owner

1. the limit counts live chats (default 1000 for each registration). a
   deleted chat gives its place back.
2. registrations are unlinkable: the gateway does not know who invited
   whom.
3. a reusable group link gives the group only, not full access. a member
   of a group writes in it with the tokens of the welcome and needs no
   registration on that gateway.
4. full access comes by a personal access invitation from a person who
   has access, or by a voucher of the operator. a personal access
   invitation spends 1 from the invitation budget of the inviter. each
   new registration gets its own budgets.
5. a new registration can invite others only after a delay (default 7
   days), with a small start budget (default 3) that grows with time up
   to a maximum (default 20).
6. a ceiling of new registrations for each day, for the whole gateway
   (default 200), bounds the growth of storage, whatever the tree of
   invitations is.
7. all limits are settings of the gateway, the same for each person on
   it; a change applies to new token issues.
8. statistics: the running server writes aggregate counters to a plain
   file `stats.json` (mode 0600) in its data folder; `imd --stats` reads
   it with no password; warnings of exhausted limits go to the server
   log. no web panel, no notifications.
9. monetization stays outside the protocol: the operator can sell
   vouchers (the same registration right as in an access invitation) by
   any payment way; a blind signature unlinks the payment from the
   chats. no blockchain.
10. the chat list shows no gateway mark; the Info of a chat names its
    gateway; the connection state shows per gateway.
11. a group join asks for an own name typed for that group (empty each
    time, no default, no prefill) and shows a request code to tell on
    another channel.
12. tokens use VOPRF (RFC 9497), the base of Privacy Pass, and the
    project records the standard behind each choice in its documents.
13. the limit counts chat tokens issued to a registration (1000), not
    live logs: blind tokens do not let the gateway count live logs. the
    delete of a chat gives a fresh token outside that count. a planned
    key turnover exchanges old tokens for new ones, so no place is
    lost. places are lost for good when the gateway removes an idle log,
    when a device with tokens is lost, and at an emergency key turnover;
    the owner accepts this (after the builder check, 2026-11-13).
14. unlinkability holds against a seized or curious database of an
    honest gateway. a hostile operator is not excluded: its known ways
    to link chats (a token key for one person, the link of one TLS
    connection) go into `docs/threat-model.md` as open until Tor. the
    key consistency check (RFC 9576) is part of this step.

## approaches for the tokens

- A, chosen: anonymous tokens on VOPRF (RFC 9497, privately verifiable,
  because the issuer is also the verifier), in the architecture of
  Privacy Pass (RFC 9576). a mature implementation exists (crate
  `voprf`). one token is one operation.
- B: blind RSA signatures (RFC 9474). publicly verifiable, which this
  design does not need; larger keys and tokens; less mature libraries.
- C: anonymous credentials with attributes (as Signal zkgroup). one
  document holds budgets and age, no token stock; complex cryptography
  and no ready crate for this case; a mistake would cost much.

## the design

### registration and tokens

- an access invitation and an operator voucher hold a one-time
  registration right: a token that the gateway signed for this purpose.
- the joiner redeems the right and gets a registration: a random
  registration key that only this profile and this gateway know. the
  gateway stores the registration with its creation time and its
  budgets, never a link to the right or to the inviter.
- a registration asks for tokens in batches (default 50, a setting):
  chat tokens (one for each new log of a chat) and invitation tokens
  (one for each access invitation). the issue is bound to the
  registration (so the gateway counts the budgets and the age); the use
  is not (VOPRF blinding).
- a new chat spends a chat token with `CreateLog` and `CreateJoinBox`.
  the delete of a chat proves ownership with the manage token of its
  log and gets a fresh chat token back, blind, so the place returns.
- the token key of the gateway turns over each period (a setting);
  unspent tokens stay valid one more period. turning the key at once is
  the emergency lever of the operator.
- the server ceiling of new registrations for each day refuses a redeem
  over it with a clear code; the client shows "this server takes no new
  people today; try again tomorrow".

### how a person gets onto a gateway

- the operator runs `imd --setup` once: the TLS key (its fingerprint is
  the pin), the VOPRF key, and the encrypted database. it can print a
  first voucher for the operator.
- `imd --voucher N` prints N codes (text and QR). a code holds the
  endpoint, the pin, and a one-time registration right that the gateway
  signed and keeps as not spent. it replaces the shared server code
  `ims1:`.
- the operator gives a code by any channel. a code is a one-time
  secret: if somebody takes it first, the real person sees "this code
  was used" and asks for another.
- the client opens the code at first start (as a server code today) or
  later from the + menu: it connects, checks the pin, makes a
  registration key, and presents the right with the public key. the
  gateway checks that the right is real and not spent, marks it spent,
  makes the registration with its budgets, and gives the first batch of
  blind tokens.
- a personal access invitation holds the same kind of right, got as an
  invitation token instead of from the operator; the redeem is the same.

### access to another gateway through a chat

- in a chat on any gateway, a person can ask a peer to "invite me to
  your server", and the peer can send "invite to my server". the
  client of the peer makes a personal access invitation of its gateway
  (one invitation token) and sends it in the chat as an app record; the
  receiver accepts it with one action. the chat is end-to-end
  encrypted, so it is a right channel for a one-time secret.
- a person can hold a spare registration on a second gateway before any
  trouble, so the loss of one gateway needs a move of chats, not a new
  way in.
- moving the chats themselves is later work (gateways step 4).

### key consistency

controller call for decision 14: an invitation holds the IDs of the
current token keys that the inviter sees, one for the chat kind and
one for the invite kind. the key ID is the full 32-byte SHA-256 of the
public key (a short ID could be forged by a birthday search). the
joiner checks that the public key the gateway gives hashes to the ID
it expects. clients also tell both key IDs of each gateway to their
peers inside the encrypted chats, as the caps record does. the two
kinds turn over on their own, so a period is identified per kind and
`starts_at`. a client that sees another key ID of the same kind for
the same gateway and period stops spending tokens of that gateway and
shows a warning.

### invitations

- a direct invitation to a new person is an access invitation and a
  chat with the inviter; it spends 1 invitation token. a group link
  spends nothing and gives the group only (decision 3).
- an invitation is one-time and has the life of today's codes; an
  expired unused invitation does not return its budget (controller
  call: the gateway cannot see that it was unused without a link).
- the invitation code holds the gateway endpoint and pin, as today, and
  the registration right instead of the enrollment secret.

### profile state with several gateways

- the profile keeps a list of gateways: local ID, endpoint, pin, the
  registration key (if any), the token stock, and a shown name. a chat
  refers to one gateway. the pin tells gateways apart; a join finds the
  gateway by the pin of the code or adds it.
- the self group and the saved messages live on the first gateway of
  the profile (controller call); the saved messages do not count in the
  limit. when that gateway is down, device sync stops and other chats
  work.
- a group member with no registration on the gateway of the group still
  uses the group (decision 3); it cannot make chats there until it gets
  access.

### statistics

- daily aggregates: new registrations and their share of the ceiling,
  tokens issued and spent by kind, live logs, used storage, quota
  refusals by kind. no per-person data.
- `stats.json` is rewritten by the running server each minute;
  `imd --stats` prints the last days as a table.
- `tracing::warn` when the daily ceiling is reached, when it is reached
  on several days in a row, and when storage nears its limit.

### group join name and request code

- the joiner types an own name for the group; it goes in `im.member.v1`
  of the key package leaf. the approver sees "says: NAME".
- the request code is a hash of the request key and the group ID, 64 to
  80 bits, shown with the symbols of `identity/`; the joiner tells it on
  another channel, the approver sees the same code next to the request.

### standards document

a new `docs/standards.md` names each standard the project uses and the
choice it supports: MLS (RFC 9420) and its suite, HPKE (RFC 9180),
Ed25519 (RFC 8032), ChaCha20-Poly1305 (RFC 8439), AES-GCM, SHA-256 (FIPS
180-4), Argon2id (RFC 9106), TLS 1.3 (RFC 8446) with pinning, base64url
(RFC 4648), VOPRF (RFC 9497) and Privacy Pass (RFC 9576), and where a
project choice departs from a standard default, with the reason.

## calls of the controller (after the builder check)

- reply logs of a join request, link replies, and similar helper logs
  are a free kind: one record, a life of 7 days, a ceiling for each day
  on the gateway. so a group-link joiner with no registration can join.
- one chat token pays for the log of a chat and its join boxes.
- the self group is made when the profile first gets a registration;
  before that a device cannot link others. the redeem gives one extra
  token for the self group, so saved messages do not count.
- one registration for each profile; its key goes to linked devices in
  the sealed link reply. the token stock is split between devices with
  no token on two devices; each device refills on its own, and the
  budgets count on the registration.
- a new operation deletes a log with its manage token and returns one
  blind token to the caller. a creator that leaves a live group keeps
  no place; the log then lives on.
- the first registrations come from `imd --voucher N` (needs the vault
  password). a paid voucher flow is not part of step 1. a registration
  from a voucher can invite at once; the 7-day delay is only for
  invited registrations.
- the request code is a hash of the MLS signature key of the joiner
  (from its key package) and the group ID; it is shown, not required.
- the invitation budget of 20 is a balance that refills, not a total
  for life.

## constraints

- no change of the MLS use or the chat protocol beyond what access and
  the join name need; an old client and a new gateway: the plan states
  the compatibility (the project is not published, so a clean break is
  acceptable).
- the server must enforce each limit; a modified client must gain
  nothing by skipping a local check.
- lines at most 75 characters, Simplified Technical English, the rules
  of `AGENTS.md`; `docs/threat-model.md` gets the new threats (a leaked
  invitation, a hostile registrant, the token key turnover).

## left to the builder

- the wire forms of the new operations and their codes;
- the stored form of registrations and token keys on the server;
- the exact batch, refill, and period values within the defaults above;
- the split of the work into tasks and their order.

## links and references

- [gateways design][gateways]
- [anonymous tokens idea](../../backlog.md)
- RFC 9497 (OPRF and VOPRF), RFC 9576 (Privacy Pass architecture),
  RFC 9578 (Privacy Pass issuance), RFC 9474 (blind RSA)
- RFC 9420 (MLS)

[gateways]: 2026-11-13-gateways-design.md
