# Remembered server choice and local removal

## approved behavior

the owner asked to show the last selected server in the next iOS group
form. it is a local suggestion, visible and changeable, not a preferred
server role. the encrypted profile remembers it. an unavailable remembered
server requires a new choice. with no remembered choice and one eligible
server, show that server directly.

the owner approved removal only for servers with no chats. confirm local
removal and explain that saved access is forgotten. reject removal if the
server has chats, holds own-device setup/sync, or is needed to keep the
profile usable. do not delete chat history, revoke a remote account, or
remove a server from other devices.

the owner chose the existing pinned TLS fingerprint as server identity. use
`ServerKey`, serialized as 64 hexadecimal characters, for native selection,
creation, alias changes, remembered choice, and removal. a reused legacy
storage slot cannot retarget an old action. retain the old profile
references through compatibility adapters. do not add a server number to
the UI or persist an allocation counter.

## persistence and checks

aliases migrate from the old slot map to a fingerprint map before its first
mutation. preserve other server names, and remove the old record in the
same transaction. remembered choice uses the encrypted GUI preference
record and defaults to none. deletion clears both preferences atomically.

check old alias migration, persistence/reopen, old-key rejection after a
different server reuses a slot, no network request during removal,
protected chat/own-device servers, confirmation/cancel, and unchanged
in-flight creation during the remember acknowledgment. run the native
creation scenarios and affected callers, then build simulator and iPhone.

## links and references

- [model](../../model.md)
- [storage](../../storage.md)
