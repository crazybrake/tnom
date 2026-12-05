# device removal: the security residuals

## status

design for release 0.1, step 3 of the order in
[release 0.1](../../release.md), "blockers". branch
`feat/removal-security`, from `master`. a small change in three parts; it
closes three items of "device removal residuals" in the
[backlog](../../backlog.md).

## intent

a removed device must lose each power that it had. three powers stay today:

1. a direct chat has no rotation of its tokens: a removed device can append
   records that nobody can read to the direct log, at the rate limit.
2. a removed device of a manager keeps the manage token of a group until
   the owner, online, rotates it.
3. a self group commit can change the names and dates of the staying
   devices: the check compares only the leaves and the primary.

## approaches

- direct chat: **chosen: the holder of the manage token rotates**, as in a
  group: when it sees a commit of the chat that removes a device (its own
  or the peer's), it rotates the write and manage tokens and gives the new
  write token to the other person in a sealed access record of the new
  epoch. set aside: a new log and a move of the chat (much work, the same
  result).
- the removed device of a manager: one sensible way: the remover is a
  device of the same person, so it holds the manage token of the group; it
  rotates with its own removal commit.
- the self group: one sensible way: a stricter check of the commit.

## the design

### 1. the tokens of a direct chat

- the creator of a direct chat holds its manage token (`create_contact`);
  both persons hold the write token.
- the holder of the manage token rotates the write and manage tokens when a
  commit of the chat that it made or read removes a leaf (a device change):
  the same two-step `RotateTokens` as `rotate` in `client/group.rs` (old
  manage, then new; both `Unauthorized`: another rotation came first),
  saved before the network call.
- after the commit merged, it sends the new write token to the other person
  in a sealed record of the new epoch (a new record kind of the direct
  chat, sealed to the leaves of the peer), and keeps it for itself. the
  removed device cannot open the record.
- the other person takes the record and sets its write token. its appends
  with the old token wait (`Unauthorized`) until the record comes, as for
  the self log.
- the rotation needs the cap `direct-access-v1` of the peer: each client of
  this version names it in its caps record, and the holder rotates only
  when the peer named it. an older client of the peer would skip the new
  record kind, its cursor would move past it, and nothing sends it again:
  it would lose write in the chat for good. so with an older peer the chat
  keeps its tokens, and the removed device keeps write (a known residual).
  an older own device of the holder skips the record: it reads the chat and
  loses write in that chat until the next rotation: nothing sends a missed
  `direct_access` record again, and its cursor has moved past it.
- a commit removes a device when a person has fewer leaves after it. the
  rekey of an adopt changes the leaf of the maker and removes none: no
  rotation.

### 2. the removed device of a manager

- when the sweep of a removal (`sweep_removed`, `remove_leaves`) starts the
  commit in a group where the own person holds the manage token
  (`holds_manage` of its role), the commit is a rotating one: new write and
  manage tokens saved with it (`Rotation`, `pending.rotated`), the server
  rotation before the append, and the access records to the members that
  hold write or manage after it (`queue_access`), as `change_by` does for a
  role change.
- a person that is not a manager has no manage token in the group, and its
  removed device had none either: nothing to rotate.

### 3. the names and dates in a self group commit

- `open_self` also compares the device entries: each staying device keeps
  its name and its link date; an add (by the primary) brings exactly the
  entries of the new leaves; a removal takes exactly the entry of the
  removed leaf. any other change refuses the commit as invalid.

## tests

- direct chat: a removal of a device of the creator, and of a device of the
  peer, rotates the tokens; the old write token of the removed device is
  refused; both persons send and read after the rotation; a stop between
  the steps goes on; with a peer without `direct-access-v1` no rotation
  happens and the chat goes on; the rekey of an adopt does not rotate.
- group: a device of a manager removes another device of the same person:
  the old manage and write tokens of the removed device are refused right
  after the removal, with no other member online.
- self group: a commit that changes the name or the date of a staying
  device is refused; a normal add and a normal removal pass.

## documents

`docs/model.md` (remove_device; "what does not exist yet" loses the direct
rotation), `docs/protocol.md` (the new record kind of a direct chat),
`docs/threat-model.md`, `docs/features.md`, `docs/backlog.md` (the three
items go), README.md "current status".
