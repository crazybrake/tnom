# the model of chats, people, and devices

## status

this document describes what a chat, a person, and a device are in the
code, and which operations on them exist. read it before the design of a
feature that adds, removes, or moves a person or a device: most such
features are a new use of an operation that exists. it is the state of
`master` on 2026-12-03. how the system runs (threads, connections, passes)
is in [architecture.md](architecture.md); the frames are in
[protocol.md](protocol.md).

## a person and a device

- a person has a root key: its member ID (`MemberId`) in each chat is that
  key. a person is a member of a chat, not a device.
- each device of a person has a leaf in each MLS group of that person. the
  root signs the leaf key for one group; the leaf carries the signature in
  the leaf extension `im.device.v1` (`crates/im-core/src/group/device.rs`).
  so a peer knows that the leaf belongs to that person, and the server
  cannot add a leaf for a person.
- at most `MAX_DEVICES` (5) leaves of one person in a group, and
  `MAX_LEAVES` (5000) leaves in a group.

## the self group

- the devices of one person form the self group: an MLS group with a log of
  its own (the self log) (`crates/im-core/src/chat_crypto/self_group.rs`).
- one device is the primary. only the primary adds a device; each device of
  the list may remove one other device; the device list in the group
  context equals the tree.
- the self log carries the events between own devices: the link of a new
  device, the moves of chats to it, own data (names, aliases, verified
  marks, read markers; stage 3b), notes (saved messages), and the move of
  history (stage 3c).
- two notices of the profile come from the self group. the self log notice:
  `Snapshot::self_log_closed` is on after 3 reads of the self log in a row
  that each end with a refused own append and no newer tokens
  (`OwnDevices::self_refusals`; it counts at most once for each read, and a
  good append or new tokens reset it). the lost removal notice:
  `Snapshot::removal_lost` names the device that this device tried to
  remove when another device rotated the self log tokens first;
  `Client::clear_removal_lost` forgets it after the app showed it.

## servers

a server's canonical identity is `ServerKey`, the pinned TLS fingerprint
already carried by its invitations. aliases and addresses are display and
connection data. the native creation, alias, remember, and removal actions
carry the fingerprint through the worker. legacy numerical gateway slots
remain adapters for existing stored chat and self-group references; they
must not become the identity of a new server operation.

all servers of a profile are equal. a new group, new direct contact code,
or personal invitation chooses its server for that operation. with multiple
eligible servers the person chooses, or iOS shows the last chosen server if
it is still usable. one eligible server is shown directly when no
remembered choice exists. the visible choice can be changed for each
operation and does not give one server a preferred role. an existing chat
and its invitations remain bound to their own server.

a server can have a local alias in this device's encrypted profile. it is
only a display name; the endpoint, pinned key, and gateway ID retain their
meaning. aliases are not sent to the server or synced to own devices. there
is no separate count limit for servers. the state loader has a 16 MiB
record limit; this is not a fixed number of servers.

the self-group log also lives on one server. its stored `own.gateway`
binding is a property of that log, not a preferred server for new chats.
`self_group_gateway()` reads that binding; `GatewayView.self_group` marks
it in runtime metadata. `GatewayView.can_create` describes creation access
on each server, including an enrollment without a registration. profile
`has_access` means that at least one server grants it. creation APIs with
no explicit server accept only an unambiguous eligible choice.

local removal is allowed only when the server has no chats, does not hold
the own-device setup or sync binding, and its removal leaves a usable
profile with at least one server. the operation forgets access and local
metadata on this device; it does not revoke a remote registration or change
another device. a new invitation, voucher, or own-device transfer can
introduce the same server again.

## a chat

- each chat is one MLS group and one log on a server (a gateway). a direct
  chat has two people; a group has roles.
- the log has three tokens: read, write, and manage. the server keeps their
  hashes. each member holds read; a member with `SEND` or a manager holds
  write; a member with `INVITE`, `REMOVE`, or `DELETE` holds manage
  (`tokens` in `client/group.rs`, `holds_manage` in `extension.rs`). the
  tokens go to each leaf of the person in a sealed access record.
- the group state is a group context extension: roles, rights, the
  invitations, the title (`crates/im-core/src/group/extension.rs`).
- an own group name is one optional hint per person, not one name per
  device. the latest revision in that person's leaves wins, including an
  explicit removal. another device's stale leaf does not restore a cleared
  name. a new linked device keeps the current name revision.
- each member checks each commit against the rules before it merges it
  (`crates/im-core/src/group/rules.rs`, `check`). the check is pure, so the
  members do not split on a decision. the author checks the rules first.
- an invitation is a join box on the server, tied to the log of the chat: a
  post to it wakes a `watch` of that log.

## the rules of a commit

from `rules.rs`:

| change | who may make it |
| --- | --- |
| add a person | a member with `INVITE`; it spends an invitation; the use of a link needs an approver (an owner, or an admin with `INVITE`) |
| remove a person | a member with `REMOVE`; never an owner |
| leave | each member; an owner only when it is the last member |
| add a device leaf | only the same person (the root of the committer), with no right; in a group, a person that is a member |
| bring a person back: one new leaf with a return link takes the place of all leaves of that person | each other member, with no right; the person is present, the number of the link is higher than the number of each of its leaves, and the commit changes nothing else; the role stays |
| remove a device leaf | only the same person, with no right, or the leaf itself by its own proposal |
| roles, admin rights, invitations | the rights of `roles`, `admin_rights`, `invitations` in `rules.rs` |

the rights are bits of `Rights`: `SEND`, `INVITE`, `REMOVE`, `DELETE`,
`GRANT`, `EDIT`.

## the operations that exist

`Client` in `crates/im-core/src/client/` and `client.rs`:

| operation | where | what it does |
| --- | --- | --- |
| `set_server_alias`, `remove_server`, `create_group_at` | `gateway_alias.rs` | key-bound server labels, unused-server removal, and group creation |
| `create_contact`, `join` | `client.rs` | a direct chat by a contact code |
| `create_group_on`, `create_invite`, `revoke_invite`, `approve`, `reject` | `group.rs` | a group and its invitations |
| `set_role`, `set_admin_rights`, `set_members_invite`, `set_title` | `group.rs`, `names.rs` | the group state, by a commit |
| `remove_member` | `group.rs` | removes a person with all its leaves (`Plan::removes`); when the person loses write or manage, the chat rotates those tokens |
| `leave` | `group.rs` | a remove proposal for each own leaf; another member commits it; this device deletes the group |
| `delete_here` | `group.rs` | deletes a chat on this device only |
| `send`, `delete_message`, `verify`, `rename`, `set_alias`, `mark_read` | `client.rs`, `delete.rs`, `names.rs` | the messages and the marks of a chat |
| `ask_access`, `offer_access`, `answer_ask`, `cancel_ask` | `asks.rs` | a member with no server access asks another in a chat |
| `link_device`, `join_device`, `confirm_link`, `initialize_from_link` | `devices.rs` | a new device joins the self group: a link code, a sealed request, the SAS on both screens, a welcome from the primary |
| the move of chats | `transfer.rs` | the primary adds a new device to each chat, one by one, with a pause of 5 to 60 s after each add; the two devices talk by self events (offer, leaf, link, key package, welcome) |
| `ask_history` and the move of history | `history_move.rs` | the primary uploads the history of each chat to a transfer log, in parts; the new device downloads it |
| `saved_chat` | `saved.rs` | the saved messages, kept on each own device |
| `remove_device` | `devices.rs` | any own device removes another, also the primary, after the profile password: a removal in the self group (a removed primary hands its role to the remover), then in each chat each leaf of the own root that no staying device named (`SelfApp::Leaves`), at once; a live device that did not tell its leaves goes too, and comes back by the return below; the remover with the manage token of the self log rotates it (`rotate_self`) and gives the new tokens to each staying device (`SelfApp::Tokens`); the self group check also keeps the name and date of each staying device; a manager's removal (the own person holds the manage token of a group) rotates the group tokens in the same commit, and a direct chat rotates its tokens at once: the holder of its manage token rotates and sends a `direct_access` record to each leaf that stays; the owner of a group where the remover has no manage token rotates later |
| bring a person back | `bring_back.rs`, `return_record.rs` | an automatic step of each member with write: it keeps the request of a person that lost all devices, waits 0 to 10 s, commits the return, and answers with the welcome and the tokens; a holder of the manage token rotates them |
| come back after the loss of all devices | `restore.rs`, `comeback.rs` | a restore of a file with a copy of the keys makes a new primary with the root keys, and it writes a request into each chat of the copy; with the answer it joins as the one device of the person, with the old history, names, and marks. an older device or restore of the person is then replaced (`Chat.replaced`, `Problem::Replaced`): it sends nothing in the chat, does not come back by itself, and the person can only delete it there; the whole profile knows it too (`State.replaced_at`, `Client::replaced`). in a group the client shows who made the welcome (`ChatView.unproved`) until another known member writes. a group that ends before that keeps the name, and its entry stays in the later copies (`State.kept`), so another restore can ask again. a chat with old tokens needs a new invitation (`ReturnState`) |
| get the roots after a lost primary | `backup_state.rs`, `key_copy.rs`, `kept.rs` | the device that removed the lost primary is the primary with no roots of the old chats (`BackupView.words_needed`). `take_roots` opens its sealed copy of the keys with the 24 words and stores the root of each chat that it has; then it can link devices. a chat that only the copy has (the lost primary did not move it), or that is lost here, stays in `State.kept` (`kept.rs`) and goes into each later copy, so a restore of a later file brings the person back into it; this device does not ask for the return itself. the entry goes when the chat lives here with its root, or when the person deletes it. without the words, `set_recovery_key_with_loss` makes a new copy with only the chats that have a root here (`chats_without_root` counts the live others) |
| the return to a chat | `transfer.rs`, `devices.rs` | a device that a removal took from a chat marks it lost (`Chat.lost`, `Problem::Lost`), commits and sends nothing in it, and tells the primary once (`SelfApp::Lost`); the primary starts a new transfer of that chat to the device and shows a notice; the device replaces the MLS group and keeps the chat record, history, own data, and the verification of the same peer key; its waiting texts of the chat show as failed. a primary that a removal took from a chat sends nothing and is not brought back (`Problem::LostPrimary`): the person leaves the chat and asks a member for a new add. a chat lost for good (on the primary, or a failed join at a return) drops its waiting deletions too. the primary drops each transfer to a removed device and sends it no welcome. a lost chat refuses a send and a deletion. a person can leave a lost chat. a message sent between the loss and the return is not readable by the returned device |

in `crates/im-core/src/chat_crypto/group.rs`: `commit` (a `Plan` of adds,
removes, and a new group state), `leave` and `leave_all` (remove
proposals), `commit_proposals`, `join_group`, `seal_to_member`,
`seal_to_leaf`. in `bring_back.rs`: `bring_back`, the commit that brings a
person back in a direct chat or a group
([rule](protocol.md#return-of-a-person)).
in `self_group.rs`: `create_self`, `add_self_device`, `join_self`.

until the return, a restored chat is not a chat of this model: `restore`
(`client/restore.rs`) puts the history of an
[archive](storage.md#archive-of-a-profile) into the vault, only to read. it
has no members to send to, no tokens, and no MLS group. when a chat with
the same group ID gets ready in the profile, the old entries move into it
and the restored chat goes.

## what does not exist yet

- the Mac and iPhone screens of the return and of a lost primary: only the
  terminal asks for the old words on a device that lives and shows the
  state of a return. until the words came, such a primary cannot link a new
  device (`DeviceProblem::NoRoots`), and a new recovery key needs a consent
  to the loss.
- a join of a new device to a chat with no work of the primary (for example
  an MLS external commit): today the primary must run each step of the
  move.

## links and references

- [project instructions](../AGENTS.md)
- [how the system runs](architecture.md)
- [protocol](protocol.md)
- [threat model](threat-model.md)
- [code map](code-map.md)
- [backlog](backlog.md)
