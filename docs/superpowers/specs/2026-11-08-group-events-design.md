# group events in the feed

## status and scope

the owner approved this design in conversation on 2026-11-08.

a member of a group sees no line when another member joins, leaves, is
removed, or gets another role, and no line for a new title. only the
member list changes. this design adds system lines to the feed of both
clients.

out of scope:

- a change of leave: a member who leaves still deletes the chat at once
  (the owner's decision).
- lines for the history before this change: old commits are applied.
- the author of a removal or a role change. a later change can add it.

## design

`merged()` in `crates/im-core/src/client/group.rs` runs after each
merged group commit and has the old and the new group state and the
list of members that left by their own proposal. it compares the two
states and appends one history entry for each change:

| change | line |
| --- | --- |
| a new member in `roles` | `X joined` |
| a member gone, in `leaving` | `X left` |
| a member gone, not in `leaving` | `X was removed` |
| another role for a member | `X is now admin` (each role) |
| another `title` | `title changed to T` |
| another `admin_rights` | `admin rights changed` |

- storage: `History` in `client/state.rs` gets `#[serde(default)] event:
  Option<GroupEvent>`, with `GroupEvent::{Joined(MemberId),
  Left(MemberId), Removed(MemberId), Role(MemberId, Role),
  Title(String), AdminRights}`. the entry is in the encrypted
  `vault.db`. old profiles read with no change.
- the own member is `You`: `You joined`, `You are now admin`.
- the first state of a group (the create or the join) gives no lines.
- an own removal keeps its current flow (the chat closes with
  `Problem::Removed`); it gives no extra line.
- snapshot: `MessageView` gets `event: Option<String>` with the text. the
  name is the alias, else the local name, never the own name, by the
  rule of `name_of`. the text of a title goes through `clean_text`.
- an event is not a message: it does not count as unread, it does not
  set `first_unread`, search skips it, it has no menu, no delete, no
  selection, no delivery mark, and it never goes to the server; each
  client makes it from the group log.
- `im-gui`: a feed row `FeedRow::Event(String)`, a grey line in the
  center, as the date row.
- `im-tui`: a line with no author, in the dim style.

## testing

- `im-evidence` with a real group of three: join, own leave, removal,
  role change, and title change give the lines at each member, with
  `You` for the own member; an event does not change `unread`.
- `im-core`: an old `State` with no `event` field reads.
- `im-gui` and `im-tui`: the feed models show an event line and skip it
  for unread and search.

## links and references

- [GUI redesign spec](2026-11-08-gui-redesign-design.md)
- [protocol: groups](../../protocol.md)
