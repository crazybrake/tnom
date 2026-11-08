# groups design

## status and scope

the owner approved this design in conversation on 2026-11-03. the written
spec needs owner review before the implementation plans start.

this design adds groups with roles and rights, invitations, leaving,
member removal, and message deletion. each group has its own identity for
each member and its own queue on the server. a direct chat becomes a
group of two members on the same model.

the design is complete. the implementation has three plans. each plan
ends with a working product. see "implementation phases".

out of scope:

- public groups, channels, group search, and a group directory.
- message edits, replies, reactions, and read receipts in groups.
- history for new members. MLS gives a new member no earlier messages.
- more than one device for each profile.
- Tor and federation.
- migration of existing profiles. this is a proof of concept with no real
  users, so an old profile refuses to open with a clear message.
- horizontal scaling. the design only keeps it possible; see "scaling".

## goals

- a person creates a group and is its owner.
- members join by a one-time code or by a reusable link with limits.
  each request from a link needs approval by a manager. see the admission
  update below; it replaces the earlier optional approval rule.
- roles are sets of rights. the owner configures the rights of the
  administrator role.
- a reader can read and cannot send.
- authors delete their own messages, and managers with the right delete
  any message.
- a member cannot be recognized in another group from data that other
  members can see. no name goes to other members unless the member sets
  one for that group.
- groups have up to 1000 members.
- the server does not decide rights and cannot change history unnoticed.

## changed decisions

ADR 0004 records these changes and replaces `PROJECT.md` items 13 and 14:

- each member has a new identity in each group: a new signature key and
  a random credential. no identity is shared between groups. this
  includes direct chats.
- each group has its own queue on the server. a client has no personal
  incoming queue for all chats.

`PROJECT.md` item 16 stays: a direct chat still needs identity
verification. in a group, verification is for each member.

phase 2 changed these parts of this design:

- the server keeps no epoch rule. each member takes the first valid
  commit of an epoch in log order and checks the rules itself.
- roles are keyed by the member key (`MemberId`), not by the leaf index,
  because a leaf index changes when members leave.
- random local names came in phase 2, with two words each. `/name`,
  `/alias`, and `/title` stay in phase 3.
- a group state holds no write token. the write token goes only to
  members with `send` or the manage token, in access records.
- a removal rotates the write and manage tokens before its commit, and
  the read token stays. a member that is offline would learn a new read
  token only from the log it can no longer read.
- `DeleteRecord` and record tokens stay in phase 3.

phase 3 changed these parts of this design:

- a deleted record keeps its number and digest on the server, so that
  the log and the hash chain have no holes.
- only group texts and deletions carry a chain point; commits carry
  none, because different commits already split the MLS states.
- message IDs are 32 bytes, not 16.
- in a direct chat, each peer deletes only its own messages.
- `/name` and `/alias` work only in groups. a reader cannot set an own
  name, because it has no write token for the commit.
- missed history no longer makes a group read-only. the member shows
  "missed group history" and stops history checks, so that a group
  whose only manager was away keeps its management.
- message selection starts with Alt-Up, not with Up, because Up recalls
  sent input. Up past the oldest sent input also starts it, for
  terminals that do not send Alt-Up.

## model

### group

a group is one MLS group and one group log on the server. the group
state extension `im.group.v1` in the MLS group context holds:

- format version, title, and group kind: `direct` or `group`.
- the rights of each role.
- the role of each member, keyed by the leaf index.
- the invitation records.
- the group settings, such as whether members can invite.

only an authenticated MLS commit changes this extension. so each member
has the same table of roles and rights.

### member identity

- each member has a signature key that exists only in this group. the
  `BasicCredential` holds that key, so the key is the member identifier.
- the key is the only identifier of a member. a name is only a label for
  people, and no name comes from the key.
- the own client gives each other member a random local name when it
  first sees the member, such as `violet-badger-river`. the name stays in
  the encrypted vault and never goes to the server or to other members.
  nobody else knows it, so nobody can choose a key or a name to copy it.
  two members of one group never get the same local name.
- different people see different local names for the same member. this
  is the cost of names that cannot be forged.
- a member can set an own name for one group with `/name`. there is no
  own name by default. the leaf extension `im.member.v1` holds it, and an
  MLS update changes it. other members see it only as a grey hint after
  the local name, such as `violet-badger-river (anna)`, never alone. when
  two members of a group use the same own name, the client marks both
  hints.
- when a person sets an own name that the person already uses in another
  own group, the client warns that the name links these groups. this
  check uses only the local vault.
- a reader can replace a local name with `/alias`. the alias also stays
  in the encrypted vault and never goes to the server or to other
  members.
- the full key fingerprint is in `/members` and `/verify MEMBER`.

### roles and rights

| right | meaning |
| --- | --- |
| `send` | send messages |
| `invite` | create and revoke invitations, approve requests |
| `remove` | remove members |
| `delete` | delete messages of other members |
| `grant` | change roles and the rights of roles |
| `edit` | change the title and the group settings |

| role | default rights | configurable |
| --- | --- | --- |
| owner | all | no |
| admin | `send`, `invite`, `remove`, `delete`, `edit` | yes, by owner |
| member | `send` | `invite` with a group setting |
| reader | none | no |

rules:

- a group has exactly one owner. only the owner gives the owner role,
  and the old owner becomes admin in the same commit.
- a member with `grant` cannot give a right that the member does not
  have, and cannot change the owner.
- the owner cannot leave while other members are in the group. the
  owner must give the owner role first.
- a direct chat has two members with the role `member` and no
  invitations. role commands are not available there.
- every member can delete own messages, change own name, and leave.

### how rights are enforced

- each client checks each commit. a proposal in a commit is valid only
  when the committer had the right in the state before the commit.
- a client hides a message from a member who has no `send` right. MLS
  authenticates the sender, so a member cannot pose as another member.
- the limit: a changed client can still send to the group. honest
  clients do not show it. the threat model records this.

## server

### group log

the server keeps one ordered log for each group. it has no members,
names, or roles.

| operation | access | result |
| --- | --- | --- |
| `CreateLog` | enrollment token | log ID; takes token hashes |
| `Append` | write token | sequence number, or `StaleEpoch` |
| `Fetch` | read token | records after a number; oldest number |
| `RotateTokens` | manage token | new token hashes |
| `DeleteRecord` | manage or record token | removes one ciphertext |
| `CreateJoinBox` | manage token | box ID and box write token |
| `PostJoin` | box write token | request number |
| `FetchJoins` | manage token | open requests |
| `CloseJoinBox` | manage token | box stops accepting requests |

- the server stores hashes of tokens, never the tokens.
- each `Append` can carry the hash of a random record token. its author
  can later delete the record on the server with that token.
- the MLS epoch is visible to the server in the clear header. the server
  accepts one commit for each epoch. a commit for an older epoch gets
  `StaleEpoch`, and its author gets the current state and tries again.
- the server keeps records for 14 days, up to a size limit of 64 MiB for
  each log. the oldest records go first.
- limits for each join box: 64 open requests, 8 KiB for each request,
  and a request rate limit.

### tokens

- all members have the read token and the write token. they are in the
  group state extension, so only members know them.
- the manage token goes only to members with `invite`, `remove`, or
  `delete`. the client seals it to the HPKE key of each such member leaf
  in a group record. a reader cannot get it. when members can invite,
  all members with `send` get it.
- when a member is removed, or loses a right that gives the manage
  token, the committer rotates all tokens in the same step. a removed
  member cannot rotate tokens, so the member cannot lock out the group.

## joining and invitations

### admission update: 2026-11-08

the owner approved these rules in conversation on 2026-11-08 and asked
for an implementation plan for another agent. this section replaces
conflicting invitation and GUI rules in earlier plans. it describes
planned behavior; the implementation is still pending.

- a one-time invitation gives the right to one successful admission.
  it is consumed by the accepted add commit, not by opening the code or
  posting a request. no second admission can use it, even with another
  name, another profile, concurrent requests, or competing managers.
- a reusable group link creates a request. an owner or administrator
  with `invite` must approve it. a member with `invite` can still create
  a link, but cannot approve its requests. one-time invitations keep the
  existing right to invite without a separate approval.
- link use and lifetime limits remain. only a successful admission
  spends a use; a pending, rejected, duplicate, or failed request does
  not. expiry and revocation still prevent admission.
- one profile has at most one active membership in a group. opening
  any code for that group opens the existing chat, even under another
  own name. it posts no request and spends no use of the code.
- one profile has at most one pending join attempt for that group.
  opening the same code, another code, retrying after a lost reply, or
  restarting resumes that attempt with its existing key and reply log.
- a former member can apply again after leaving or removal. a new
  one-time invitation permits admission; a live group link requires a
  new approval. the former one-time invitation stays consumed.
- names and aliases never establish identity. membership keys remain
  separate for each chat. independent profiles cannot be identified as
  the same person; a global identity or permanent person ban is out of
  scope. these are client guarantees for one profile.
- direct chat invitations keep their existing behavior.

the selected approach enforces these rules in the shared core, with
matching terminal and GUI controls. changing only the link form would
leave other callers able to bypass approval. using one global member
key would violate ADR 0004. both alternatives are rejected.

the implementation plan uses the existing random MLS group ID in the
sealed group code metadata to recognize all codes for the same group.
this is an implementation choice, not a new global user identity. the
welcome must match that ID before it replaces stored MLS state. the
code format change and old-code rejection must be explicit; no silent
fallback to automatic admission is allowed.

see the [group admission plan]. its unchecked steps are the handoff;
do not treat this approved design as an implemented feature.

### invitation code

an invitation code holds:

- the server endpoint and pin.
- the join box ID and the box write token.
- the invitation secret.
- the group title, encrypted with the invitation secret.

it does not hold a member key or the group log ID, so it does not show
who made it.

### invitation records

each invitation has a record in the group state: ID, kind (`once` or
`link`), uses left, expiry, approval flag, and the creator leaf. creating
or revoking an invitation is a commit, so all members agree on the uses
that remain.

### join flow

1. the joining client makes a new identity for this group and a temporary
   reply box on the server.
2. it posts a join request to the join box. the request is encrypted with
   the invitation secret. it holds an MLS key package, the reply address,
   a display name, and a proof of the secret.
3. a member with `invite` checks the request when online: the invitation
   exists, is not expired, and has uses left.
4. with the approval flag, the request waits. managers see it in
   `/requests` and decide with `/approve N` or `/reject N`.
5. the member adds the person with a commit. the commit also lowers the
   uses that remain.
6. the new member gets the MLS welcome in the reply box. the welcome
   carries the group state, so the new member gets the tokens.

if two managers add the same request at the same time, the log keeps the
first commit. the second manager sees that the key package is in the
group and does not add it again.

the joining client shows "waiting for a member" or "waiting for
approval" until the welcome arrives.

### revocation

revoking an invitation removes its record and closes its join box. a
later request to that box fails.

### leaving and removal

- `/leave` sends an MLS remove proposal for the own leaf and deletes the
  group on this device. the next online member commits it. no right is
  necessary for this commit.
- `/remove MEMBER` needs `remove`.
- a person cannot be blocked for all time. each group gives a new
  identity, so nobody can recognize the person. the remedy is to revoke
  the invitation that was used. the threat model records this.

## messages

### order and processing

- clients process the log in order. for each epoch, the first commit
  that is valid for MLS and for the rights table wins. the other commits
  for that epoch are skipped by all honest clients in the same way.
- clients keep the keys of 3 past epochs, so that they can decrypt
  messages that were sent during an epoch change.

### message IDs and deletion

- each message has a random 16-byte ID inside the encrypted content.
  later edits, replies, and reactions can use it.
- a deletion is a signed record: "delete message ID". a client accepts it
  from the author of the message, or from a member with `delete`.
- the client then erases the text in its vault and shows "message
  deleted". the server removes the ciphertext with the record token or
  the manage token, so offline members do not get it.
- the limit: a person who already read a message can keep it. a changed
  client can ignore the deletion. the threat model records this.

### delivery state

- direct chat: `·` queued, `✓` accepted by the server, `✓✓` received by
  the peer, as now.
- group: `·` and `✓` only. receipts from many members cost much and show
  member activity.

### missed history

if the oldest record on the server is newer than the cursor of the
client, the client missed records. it shows "missed group history; join
again" and becomes read-only for that group.

### detection of a changed history

- each client keeps a hash chain over the log:
  `h(n) = SHA-256(h(n-1) || n || SHA-256(record n))`.
- each message and commit carries, inside the encrypted content, the
  sequence number and chain hash that its author saw last.
- a receiver compares that value with its own chain at that number. a
  difference means the server showed different histories. the client
  shows a red line "group history differs between members" and keeps it
  until a member joins again.

## names

- a member is shown by alias, else by random local name. an own name that
  the member set is only a grey hint after it.
- `/name NAME` sets an own name in the active group. `/name` with no
  value removes it. no own name is set by default.
- `/alias MEMBER NAME` sets a local alias. `/alias MEMBER` removes it and
  shows the random local name again.
- `/title NAME` sets the group title for all members. it needs `edit`.
- `/rename NAME` stays a local label for the chat that only the own client
  shows.
- in a direct chat, the client shows the alias or the local name of the
  peer.
- the bottom line shows the own name in the active chat, or "no name".

## commands and screen

new registry commands. a later GUI uses the same actions.

| command | action | right |
| --- | --- | --- |
| `/group NAME` | create a group | none |
| `/contact` | create a code for a new direct chat | none |
| `/invite` | create a one-time code for the active group | `invite` |
| `/link [uses=N] [days=N]` | create an approval-only link | `invite` |
| `/invites`, `/revoke N` | list and revoke invitations | `invite` |
| `/requests` | show join requests | `invite` |
| `/approve N`, `/reject N` | decide a join request | `invite` |
| `/members` | show members, roles, and fingerprints | none |
| `/role MEMBER ROLE` | change a role | `grant` |
| `/rights ROLE +RIGHT -RIGHT` | change the rights of a role | `grant` |
| `/remove MEMBER` | remove a member | `remove` |
| `/title NAME` | set the group title | `edit` |
| `/name [NAME]` | set or remove the own name here | none |
| `/alias MEMBER [NAME]` | set or remove a local alias | none |
| `/verify MEMBER` | compare the code of one member | none |
| `/leave` | leave the group | none |

- `/join CODE` accepts all codes: direct chat, one-time group, and link.
- the old `/invite` for a direct chat becomes `/contact`.
- `MEMBER` is an alias, a local name, or a unique prefix of one.
  an own name of a member does not select the member, because anyone can
  choose any own name. an ambiguous value selects nobody.
- a command that needs a right is shown in suggestions only when the own
  role has it.

screen changes:

- top line: title, member count, and own role, such as
  `team · 12 members · admin`.
- each message shows the alias or local name of the sender, with the
  own name as a grey hint when the sender set one. a verified member has
  `✓`.
- changes of membership and roles are grey rows in the message view.
- open join requests show on the top line as `2 requests`.
- a reader sees "read only" in place of the composer.
- message selection: Up in an empty composer selects messages. Up and
  Down move. Delete deletes after confirmation. Esc ends selection.

## verification display

the verification code is easier to compare as emoji or words than as 64
hexadecimal characters.

- the shown value is the first 128 bits of the verification code. a
  static code allows an offline search for keys, so a shorter value is
  not safe.
- 128 bits are 22 symbols from a fixed list of 64 emoji. each emoji has
  one English word for comparison by voice. the list is part of the
  protocol, so each client and a later GUI show the same symbols.
- the default view shows 22 emoji in rows of 6, with no words.
- the key `h` in the verification panel cycles: emoji, words, hexadecimal
  code, then emoji again. the hexadecimal view shows the full code.
- when the terminal cannot show emoji (`TERM=linux`, or a locale with no
  UTF-8), the cycle starts with words. `--check-terminal` reports the
  default view.
- this change belongs to phase 2.

## data at rest

- the client vault holds all group identities, MLS state, the state
  extension, invitations, own names, local names, aliases, cursors, chain
  hashes, and drafts.
- the server holds logs, join boxes, and token hashes. it holds no
  member list, name, title, or link between logs.
- the profile format version changes. an old profile gives "this profile
  was made by an older version; create a new profile".

## metadata

- the server sees network addresses and timing. a client that reads
  several logs from one address lets the server guess that the logs have
  one reader. members of a group cannot see this. Tor will close it
  later.
- partial measures in this cycle: one connection for each group log, and
  reads of different logs in random order with random delays.

## threat model additions

- read-only depends on honest clients.
- deletion cannot remove text that a person already read.
- a person cannot be blocked for all time across invitations.
- the server can refuse to deliver or can delay, and clients detect
  different histories but cannot force delivery.
- the server sees one network address for the logs of one client.

## testing

- rights: a table test of role, right, and action, including commits by
  members without the right, a reader who sends, and grant limits.
- convergence: random orders of concurrent commits from several
  managers. all clients reach the same MLS epoch and the same state
  extension.
- a malicious server stub shows different histories to two members. both
  clients must show the history warning.
- join flow: one-time code, link with limits and expiry, approval,
  revocation, duplicate approval by two managers, and an expired code.
- token rotation: a removed member cannot read new records, cannot
  rotate tokens, and cannot delete records.
- deletion: by the author, by a manager, refused without the right, and
  absent for an offline member.
- missed history after the retention time.
- real terminal proof with three clients: create a group, join by link
  with approval, set roles, a reader cannot send, delete a message, leave,
  and remove a member. raw-byte scans of disk and logs for names, titles,
  messages, codes, and tokens.

## implementation phases

1. foundation: identity for each group, the group log on the server, the
   new profile format, and direct chats on this model.
2. groups: `/group`, roles and rights, both invitation kinds, requests and
   approval, leaving, removal, and token rotation.
3. remaining parts: message deletion, names and titles, history
   detection, and the complete terminal proof.

each phase gets its own implementation plan.

## scaling

no code in this cycle. these rules keep scaling possible:

- the unit of load distribution is one group log. the server has no
  state that joins logs, and no global sequence.
- IDs are random 32-byte values, so that a hash of the ID can select a
  node.
- limits are for each log and each join box.

a later design can:

- place logs on nodes by their ID.
- replicate each log inside a trusted cluster with a consensus protocol
  such as Raft. this is not a blockchain: the nodes trust each other, and
  the goal is availability.
- keep front servers with no state, which route each request by log ID.

## links and references

- [group admission plan]

[group admission plan]: ../plans/2026-11-08-group-admission.md

- [project overview](../../../PROJECT.md)
- [console interface design](2026-10-31-console-ui-design.md)
- [protocol](../../protocol.md)
- [threat model](../../threat-model.md)
- [RFC 9420: the Messaging Layer Security protocol][mls]

[mls]: https://www.rfc-editor.org/rfc/rfc9420
