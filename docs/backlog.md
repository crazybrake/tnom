# backlog

## status

tasks that have no plan yet. each task gets a spec and a plan before work
starts. the order is not a priority.

## anonymous tokens for server access

### problem

a client needs the enrollment secret of the server to create a log. the
secret is one for all clients, so an operator must give it to each person
through a trusted channel. a leaked secret lets anyone create logs until
the operator rotates it, and then each client needs the new secret.

a personal code for each person, given at the first registration, would
fix this, but the client would show it at each new log. then the server
can link all chats of one person, which breaks the separate identity of
each chat ([ADR 0004](adr/0004-identity-and-log-for-each-chat.md)).

### idea

use anonymous one-time tokens with blind signatures, in the style of
Privacy Pass:

1. a person registers once: by an invitation of the operator, or openly
   with a limit for each address or a proof of work.
2. the client gets a batch of tokens that it blinds before the server
   signs them.
3. each new log uses one token. the server checks its own signature and
   that the token is not used, but it cannot link the token to the
   registration.

### results

- access for each person, which the operator can stop for new tokens.
- no shared secret to give out or to rotate.
- a leaked token costs one log.
- the server still cannot link the chats of one person.

### open points

- which blind signature scheme (for example RSA blind signatures, RFC
  9474, or a VOPRF, RFC 9497) and which Rust crate.
- how many tokens in a batch, how a client gets more, and how the server
  stores used tokens.
- how an operator invites a person, and how an open server limits
  registrations.
- how the change replaces `/enroll` and `imd --rotate-enrollment`.

## reply to a message

the owner asked on 2026-11-09 for a reply: a message that names an
earlier message and shows a short quote of it. the reference goes
inside the encrypted text, so it is a protocol change; it needs a spec
for the record format, a deleted or unknown target, and both clients.

## rights for one member

the owner asked on 2026-11-09 for rights that an admin gives to one
member: invite and approve join requests. today the admin rights are
one set for the role, and only an owner or admin approves a link
request. it changes the group state format and the commit rules, so it
needs its own spec after the group admission plan.

## GUI requests of 2026-11-09

the owner asked for these after the group admission plan:

- chat menu: drop "Open in new window" and "Info" as the only items
  (a click on the chat header opens Info); add "Leave the group",
  "Rename", and "Reset the name".
- Info: put each button on the same row as its field, at the right.
- group feed: a click on a sender name opens a member menu with the
  local name, the own name, and the alias, and the actions remove,
  rights, and "more" (a pane with the member details to edit).
- composer: no focus ring; the blinking caret shows the focus.
- feed: while the feed scrolls, the date of the top row shows at the
  top; it goes about two seconds after the scroll stops.

## anonymous direct contact from a group

### problem of contact

groups are anonymous: a member knows the others only by a local name.
a member who wants to talk to another member alone has no way to do it
without a contact code from outside, which shows who the person is.

### idea for contact

a member sends a contact request to another member inside the group,
sealed to that member. the receiver accepts or ignores it. on accept, a
new direct chat starts with new keys, so that the direct chat does not
link to the group identity on the server. the owner asked for this on
2026-11-08.

### open points for contact

- spam: a limit of requests, and a group right to send them.
- whether the direct chat shows that it came from a group.

## more devices for one account

### problem of one device

each profile is one device with its own MLS keys. a person cannot use one
account on a Mac and a phone, and settings cannot show the active
sessions of an account.

### idea for devices

- each device is its own leaf in each MLS group of the account.
- a new device joins with a QR code from a device that the account has.
- a device list in settings, with "remove device", which removes the leaf
  from each group.

### open points for devices

- how the members of a group see that two leaves are one person.
- how the verification code covers more devices.
- how a new device gets the history, or if it gets none.
- the change to the protocol and the threat model.

## links and references

- [project](../PROJECT.md), open question 3
- [threat model](threat-model.md)
- [protocol](protocol.md)
- [RFC 9474: RSA blind signatures][rfc9474]
- [RFC 9497: oblivious pseudorandom functions][rfc9497]
- [RFC 9578: Privacy Pass issuance protocols][rfc9578]

[rfc9474]: https://www.rfc-editor.org/rfc/rfc9474
[rfc9497]: https://www.rfc-editor.org/rfc/rfc9497
[rfc9578]: https://www.rfc-editor.org/rfc/rfc9578
