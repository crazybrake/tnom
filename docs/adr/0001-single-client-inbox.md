# one incoming queue per client

## status

accepted by the project owner during architecture design.

## context

the first version is an ncurses messenger on Linux and macOS, with a
conventional store-and-forward server. it supports direct and group chats
and one stable identity per user. transport is a separate boundary; Tor
will be implemented later.

the queue model must support offline delivery, retries, acknowledgements,
and recovery without exposing message plaintext to the server. metadata
anonymity from the first-stage server is outside the initial scope.

## decision

use one incoming queue per client for messages from all chats. the client
authenticates and processes each encrypted envelope before assigning its
content to a local conversation.

keep the queue identifier separate from the permanent user identity and the
transport endpoint. separate permission to read and acknowledge the queue
from permission to submit messages. this decision does not choose whether
writers share a capability or receive separate credentials.

## alternatives

- separate queues per contact: allow independent queue-level access
  management, but increase queue lifecycle and group-delivery complexity.
- separate queues per group and recipient: separate conversation traffic,
  but require more queues and routing updates as group membership changes.

neither alternative by itself prevents correlation through connections,
timing, or the conventional server's observation of client IP addresses.

## consequences

- one incoming stream simplifies the initial fetch, retry, and recovery
  model across chats.
- the server can associate traffic addressed to the same queue. this is an
  accepted limitation of the first version.
- sharing a queue must not grant writers permission to fetch or delete
  other messages.
- queue order must not be treated as authenticated MLS group order.
- queue contents and operational secrets remain subject to the project's
  encrypted-persistence requirement.
- this decision does not define multi-device identity sharing, message
  receipts, invitation encoding, or group membership authority.

## remaining design work

- distribution, rotation, and revocation of write credentials.
- client and server behavior after a queue or credential is compromised.
- group fan-out and recovery after partial submission to recipients.
- envelope routing, authentication, deduplication, and ordering.
- queue creation policy, retention limits, quotas, and admission controls.

## verification requirements

- a write credential cannot fetch, acknowledge, or delete queue contents.
- messages for different chats can share a queue without being displayed in
  the wrong conversation.
- a repeated envelope is not displayed twice after retry or restart.
- server order cannot bypass authenticated membership and epoch checks.

these are requirements for the implementation plan, not completed tests.

## links and references

- [project architecture](../../PROJECT.md)
