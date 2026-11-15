# gateways stage C: invitations

## status

owner decisions of 2026-11-15, from a design discussion. this document
refines [the access design][access] for stage C of the gateways roadmap
(see [the stage A plan][planA], section "roadmap"). it is the input of a
plan; no code of stage C exists yet.

## intent

today each new person needs a voucher of the operator. a contact code or a
group code brings a person into a chat only when that person already has
access to the server of the chat; else the join stops with "You have no
access to this server". the cause: the joiner makes its own reply log, and
a new log costs a chat token.

stage C lets people bring people:

- a person with access gives another person full access to its server by a
  personal invitation, from its own invitation budget;
- a group link brings a person into the group with no access to the server;
- a group member with no access can ask a member for access inside the
  group, and get it there.

the owner wants each part testable on live devices when it is done, so each
part comes with its GUI and terminal screens, not in stage E only.

## goals

- a joiner of a chat creates nothing on the server of the chat;
- full access to a server by a personal invitation, which spends 1 from the
  invitation budget of the inviter;
- a profile that starts from a group link alone and uses only that group;
- "ask for access" and "invite to my server" inside any chat, with the
  invitation readable only by its receiver;
- a personal invitation code for a new person, given outside the program,
  that gives access and a direct chat with the inviter;
- the final voucher format and a QR output of `imd --voucher`;
- screens for each part in `im-gui` and `im` (terminal).

## non-goals

- temporary contact from a group (step 3 of [the gateways design][gw]);
- a move of chats between gateways;
- the removal of the enrollment path and of `ims1:` (stage E);
- the group join name and the request code (stage D);
- the command-line tool for chats and invitations (backlog item
  "command-line tool for chats and invitations").

## anti-goals

- a free log of any kind: a person with no registration must not be able to
  make storage grow by its own action, other than records in the logs that
  it was let into;
- a link that the gateway can make between an inviter and the person it
  invited, or between a request for access and the registration that
  follows (beyond the known connection link, threat a4);
- an invitation that another member of a group can take before its
  receiver;
- a client that decides its own budget: the gateway counts the budgets, the
  client only holds what the gateway gave.

## decisions of the owner

1. a person with no registration on a gateway knows nothing of that
   gateway. a personal invitation that comes in a chat on another gateway
   gives a registration and tokens on the new one.
2. a group link gives the group only: no registration, no right to make
   chats, codes, links, or invitations, also for an admin of the group. the
   person writes and reads in the group only.
3. a profile can start from a group link alone (choice "a"). it has no self
   group, so no other devices and no saved messages, until it gets access
   by an invitation or a voucher. the client tells the person why these
   actions are missing.
4. inside a group, a member with no access asks a member for access with a
   service record ("ask for access"); the asked member accepts or refuses;
   the invitation goes back in the group, sealed to the asker. a member
   with access can also offer it first ("invite to my server"). no
   temporary direct chat for this.
5. the parts come with their screens, so that each part can be tested
   alone.
6. the invitation budget is counted by the gateway only (stage A:
   `invite_balance`, start 3, +1 each 7 days up to 20, none in the first 7
   days of an invited registration). the client holds a few invitation
   tokens that the gateway issued, so that an invitation needs no extra
   round trip; a changed client cannot get more than the gateway gives.
7. a plain contact code lets a person with no access into the direct chat
   (2026-11-15, after the builder check), as a group link does: the profile
   has that chat only, as in decision 3, and can ask for access in it. no
   invitation is spent.
8. no compatibility with old builds for now: the protocol version goes to
   4; the server, each device of the owner, and the iOS branch update
   together.
9. version 4 is the first version that can grow without a break (part 0,
   2026-11-15): after the release of the system, a new feature must not
   break old clients. the features of stage C are the first named features.

## approaches

### the reply to a joiner

- A, chosen (owner decision 2): the reply goes into the join box. each join
  request has one reply slot; the manager of the box writes the welcome
  there; the joiner reads it with a read token that it chose in its
  request. the box is paid by its maker, and a box holds at most 64 open
  requests, so no free log appears. the reply logs of a device link go the
  same way, so they stop costing a token.
- B, refused: a free short-lived log for a joiner. one client can make them
  with no count; this is the attack the limit exists against.
- C, refused: the maker of the box makes the reply log after the request.
  the joiner has no channel to learn the log, which leads back to A.

### the right in a personal invitation

- A, chosen (builder call): a new operation turns one invitation token into
  a one-time right of kind `invite` in the existing `rights` table (stage A
  has the kind). the code holds the 32-byte right, as a voucher does, and
  `Redeem` stays one operation for both kinds. the token is blind, so the
  right has no link to the inviter. the right gets an expiry, so the server
  drops unused rights; a voucher right has none.
- B: `Redeem` takes the invitation token itself. no new operation and no
  stored row, but the code grows by about 128 bytes (bad for a QR), and the
  token lives as long as its key, not as long as the invitation.

### the invitation inside a chat

- A, chosen (owner decision 4): app records in the chat. the ask carries a
  one-time X25519 public key; the answer is sealed to it with HPKE, as the
  link reply is (`im-link-reply-v2`). a member who sees the record cannot
  open it.
- B, refused: a temporary direct chat. the asker cannot make its log, and
  it belongs to step 3 of the gateways design.

## the design

### part 0: a protocol that can grow

each level has its own peer, and the peer tells what it can do; a side uses
a feature only when the peer told it.

- client and server: a new operation `hello {}` gives
  `hello {min, max, features}`: the range of protocol versions that the
  server takes and the names of its features (for stage C: the reply slots,
  `make_right`, `balance`). a small addition is a new name, not a new
  version; the version goes up only for a break. a client sends a new field
  or operation only when the server named its feature; the server sends a
  new reply field only for a request that used that feature. so both sides
  keep the strict parse (`deny_unknown_fields`). a request with a version
  under `min` gets a new code `upgrade`, and the client shows "Update the
  app to use this server".
- client and client in a chat: one rule for each feature of a chat, as
  `devices-v1` today: a feature is on in a chat when each writer named it
  in its `caps` record. a record that a client can skip goes behind `caps`;
  a change of the group state that each member must understand goes behind
  `RequiredCapabilities` of MLS, so a client that cannot read it cannot
  join. the backlog item on version skew (`devices-v2`) uses this rule.
- codes: a reader that does not know the magic of an `im:` code that has
  the form of a code shows "This code is from a newer version; update the
  app", not "invalid code".
- the listed token key gets a `suite` field (today `ristretto255-SHA512`),
  so that a later suite needs no new version.
- release rules that need no code now go to the backlog: how long a server
  takes the version before, and stored example frames and codes of each
  version that the tests read.

### part 1: reply slots in the join box

- `PostJoin` gets `reply_hash`: SHA-256 of a random 32-byte read token of
  the joiner. a post of the same bytes gets the same number, as today.
- a new operation `Reply {log, manage, join_box, number, reply}` writes the
  reply of one request, once; a second write gets `conflict`. the reply is
  at most one record (131072 bytes) and counts in the payload limit of the
  log (64 MiB).
- a new operation `FetchReply {join_box, number, read}` gives the reply, or
  `Done` with no reply yet. a wrong read token gets `unauthorized`.
- a closed box keeps its requests and replies, so a joiner reads its
  welcome after a one-time code closed the box. a box and its slots go with
  their log, and also after 14 days, as records do.
- the client: a direct join, a group join, and a device link stop making a
  reply log; the welcome (`IMW2`) and the link reply go into the slot. the
  join attempt keeps the read token in place of the reply log.
- codes: the reply log fields leave the link code. new magics for the
  contact code, the group code, and the link code, because an old build
  would wait in a reply log that nobody writes. an old code gets the text
  "This code is from an older version".
- (my call) a flood of requests into the box of a group link is not new:
  today a holder of a link can fill the 64 open requests, and real joiners
  then get `quota`. a post creates no storage beyond the box limit. stage C
  keeps this and adds it to the backlog.
- the stage B follow-up "helper logs cost a chat token and get no refund"
  ends here.

### part 2: a profile with a group only

- the first start accepts a group code next to a voucher, a server code,
  and a link code. the profile gets the gateway of the group with no secret
  and no self group.
- the profile state marks that there is no self group. the actions that
  need one (link a device, saved messages, a new chat, a contact code, a
  group code or link, an invitation) are off, with one text: "You have no
  access to this server. Ask a member for access." the group works.
- the same holds for each gateway of a profile that has no registration
  there: the actions that make a log on it are off for its chats.
- when the profile later gets a registration (part 3 or a voucher), it
  makes its self group on that gateway, as a voucher start does today. the
  first gateway with a registration holds the self group; the rule "the
  lowest `GatewayId`" changes to "the lowest one with access" (a stored
  form; see the storage document).

### part 3: an invitation token becomes a right

- the client issues invitation tokens (`Issue {kind: Invite}`) in a small
  stock (builder call: 1 at a time, at the first invitation, as the balance
  is small), on a connection apart from the spend.
- a new operation `MakeRight {token, right_hash, expires_at}` spends one
  invitation token and stores a right of kind `invite` with the hash and
  the expiry (at most 30 days). `Redeem` refuses an expired right with
  `expired`. the daily ceiling of registrations holds as for a voucher.
- an invitation code holds: the endpoint, the pin, the right, and the two
  key IDs that the inviter sees (chat and invite), for the key consistency
  check of [the access design][access]. the joiner checks the keys of the
  gateway against them before the redeem.
- the screens show the invitation balance as the gateway gives it and, in
  the delay, the date from which the person can invite. (my call) a new
  operation `Balance {secret}` gives `balance {invite, next_at}`: the
  refilled balance and the time of the next step, or the end of the delay.
  it changes nothing on the server.
- (my call) the right lives as long as its code: 24 hours for a personal
  invitation code (part 5), 7 days for a grant in a chat (part 4). the
  server deletes an expired right; its budget is lost, as the access design
  says.
- (my call) a right is not a token, so a key turnover after `MakeRight`
  does not touch it. the key IDs of a code are checked as the told lists of
  stage B: the same kind and period with another key is a split and stops
  the redeem with the split warning; a newer key than the code names is not
  a split.

### part 4: ask for access and invite to my server

- records (app records, as `caps` and `keys`; an old client skips them):
  - `access_ask {to, reply_key}`: to a person (the root of the asked
    member), with a one-time X25519 public key;
  - `access_offer {to}`: an offer from a member with access;
  - `access_grant {to, sealed}`: the invitation code of part 3, sealed with
    HPKE to `reply_key` (info `im-access-grant-v1`, aad the leaf of the
    asker);
  - `access_refuse {to}`.
- an offer makes the client of the receiver ask the person; a yes sends an
  `access_ask`, so each grant answers an ask with a fresh key.
- a grant is for the gateway of the chat when the asker has no access
  there; in a chat where both have access (a direct chat on another
  gateway), the inviter picks one of its gateways (builder call: the first
  that the asker does not have, chosen on the screen).
- one ask gets at most one grant: the device of the inviter that sends the
  grant first wins, and the others see the grant and stop (builder call on
  how a device sees it).
- (my call) an ask goes to one person, and only that person answers. the
  asker can cancel an open ask and ask another member. an ask ends with a
  grant, a refuse, a cancel, after 7 days, or when the asked person leaves
  the group; the screen of the asker shows which.
- the receiver opens the grant, checks the keys, redeems, and gets the
  gateway with a registration; if it had no self group, part 2 makes it.
- screens: "Ask for access" on a member card; at the asked member, a bar
  "NAME asks for access to the server [Accept] [Refuse]"; at the asker,
  "NAME offers access [Accept] [No]"; and the state of an open ask.

### part 5: a personal invitation code

- a new `im:` code: a direct contact code plus the right and key IDs of
  part 3, one magic of its own. it lives 24 hours as a direct code; the
  right lives as long.
- a new person opens it at the first start: redeem, self group, then the
  direct chat with the inviter. a person who has access there already joins
  the chat and does not redeem; the right is then unused and the budget is
  not returned (decision of [the access design][access]).
- the inviter picks on the screen "contact code" (the chat only, costs no
  invitation; decision 7) or "invitation with access" (costs 1).
- part 2 covers a first start from a plain contact code too: the profile
  then has one direct chat and no self group.

### part 6: the voucher format and QR

- the voucher becomes an `im:` code with its own magic and the same fields
  (endpoint, pin, right); `imv1:` is still read until stage E.
  `imd --voucher N` prints each code and, with `--qr`, a QR of it in the
  terminal.
- `docs/protocol.md` gets the section "codes" with one table of all codes
  (backlog item "one list of the codes").

## constraints

- the server operations of stages A and B stay; part 1 adds `Reply` and
  `FetchReply` and a field of `PostJoin`, part 3 adds `MakeRight` and
  `Balance`. the protocol version goes to 4 (decision 8); the server
  refuses version 3 with `invalid`, as today for another version.
- a token stays in the stock until the server answers; the rules of stage B
  for refusals hold for invitation tokens too.
- AGENTS.md rule 4: each part updates README.md, `docs/features.md`,
  `docs/protocol.md`, `docs/storage.md`, and `docs/threat-model.md` in the
  same change; each new flag has its default and an example.
- lines at most 75 characters, Simplified Technical English.

## left to the builder

- the order of tasks inside a part, and the test names;
- the exact JSON of the new records and the byte layout of the new codes;
- the stock size of invitation tokens, and when it refills;
- how the devices of one inviter agree on one grant;
- the text of each new error.

## links and references

- [the access design][access]
- [the gateways design][gw]
- [the stage A plan][planA]
- [the stage B plan](../plans/2026-11-14-gateways-b-client-access.md)
- [protocol](../../protocol.md)
- [backlog](../../backlog.md)

[access]: 2026-11-13-gateways-access-design.md
[gw]: 2026-11-13-gateways-design.md
[planA]: ../plans/2026-11-13-gateways-a-server-access.md
