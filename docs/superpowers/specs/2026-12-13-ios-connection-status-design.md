# iOS service connection indication

## intent and approved behavior

the owner approved this design on 2026-12-13. a person must see whether the
app is trying to reach a server or waiting to try again.

- show `Connecting…` with a spinner during the first attempt.
- show `Reconnecting…` with a spinner during a retry after failure.
- between failed attempts, show
  `Server unavailable · Retrying automatically`.
- after recovery, return to the normal header and online indication.
- show the indication in the chat list and the open chat header. the chat
  header uses the server of that chat.

on resume, show `Reconnecting…` immediately, before the worker starts its
attempt; do not reuse the last online confirmation. during a real attempt,
an affected onion server shows `Connecting to Tor… N%`. this clarification
was added by the owner during implementation.

## approaches

the owner selected explicit attempt and retry states over keeping `offline`
with a static explanation. explicit states explain both progress and the
wait after a failure. the existing Tor progress remains useful during onion
bootstrap.

## constraints

keep network work on the worker. use worker events for progress; a spinner
alone is not proof that an attempt runs. keep the existing retry schedule
and transport behavior. normal sync of an online server must not show
reconnecting. a down server must not mark a healthy chat on another server
as down.

respect reduced motion. keep status text accessible and readable on a
narrow phone. the full waiting explanation may use two lines. do not put
addresses or raw errors in these labels. do not claim a failure is
permanent.

lock, network pause, and worker stop must clear active attempt state.
resume starts a new real attempt. Tor bootstrap progress has precedence for
an affected onion server during an active attempt; a failed bootstrap
between attempts must explain automatic retry rather than spin forever.

## scope and verification

this changes iOS presentation and shared in-memory worker progress. it adds
no stored or wire type, timer, dependency, or network request. desktop and
terminal presentation stay as they are. iOS stays out of release 0.1;
scenario 11 is related, but no existing release acceptance mark changes.

verify event ordering, first failure and retry, recovery, partial server
failure, Tor, reduced motion, and lifecycle cleanup with focused app and
GUI tests. check the simulator before a physical device. a device
installation is separate work.

## links and references

- [implementation plan](../plans/2026-12-13-ios-connection-status.md)
- [architecture](../../architecture.md)
- [iOS guide](../../ios.md)
