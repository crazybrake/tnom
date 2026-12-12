# an identity and a log for each chat

## status

accepted by the project owner on 2026-11-03. this decision replaces
`PROJECT.md` items 13 and 14.

## context

the first version had one stable identity for each profile and one incoming
queue for each client. members of two chats could recognize one person by
the shared identity, and the server could link all chats of a client by its
queue. the owner requires that a member cannot be recognized outside a
group, including in another group.

## decision

- each chat has its own signature key and credential for each member. no
  key or credential is shared between chats.
- each chat has its own log on the server. the server orders its records
  and holds only hashes of its tokens.
- a direct chat is an MLS group of two members on this model.
- profiles and codes of the earlier format do not open. the software was
  never published, so no migration is needed.

## consequences

- members cannot link a person across chats from data they can see.
- the server still sees one network address for the logs of one client and
  can guess that they have one reader. Tor will close this later.
- each chat has its own verification code, so a person compares a code for
  each chat.
- a log for each chat is the unit for later load distribution.

## links and references

- [groups design][groups]
- [protocol](../protocol.md)
- [project overview](../../PROJECT.md)

[groups]: ../superpowers/specs/2026-11-03-groups-design.md
