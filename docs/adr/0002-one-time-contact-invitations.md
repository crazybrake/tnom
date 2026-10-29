# one-time contact invitations

## status

accepted by the project owner during architecture design.

## context

the terminal client shows a chat list and allows the user to create a new
chat. the first version has one stable identity per user and one incoming
queue per client. it does not use phone numbers or a public user directory.

users need a way to start a conversation and give consent to receive
messages from a new contact.

## decision

use a one-time invitation to establish a new contact. the invitation
provides the identity and delivery information needed for contact setup;
its exact fields and wire format remain to be designed.

the accepted user flow is:

1. Alice creates an invitation in the client and shares it with Bob
   outside the messenger.
2. Bob selects the new-chat action and imports the invitation text.
3. the clients validate the setup data and establish the contact. both
   users can then exchange messages in the chat.

Alice gives consent by creating and sharing the invitation. Bob gives
consent by using it. no second approval step is required. protocol
validation and the exchange of setup messages are still required.

one invitation establishes at most one contact. it must not be used as a
permanent public address for new contacts. retries of the same setup must
not create duplicate contacts or chats.

## alternatives

- a permanent address with incoming contact requests: supports publishing
  an address, but needs a request list and an accept or reject action.
- a second approval after invitation use: lets the inviter review each
  request, but adds another user action to the accepted consent flow.

## consequences

- the new-chat action can accept invitation text without a user directory.
- the inviter does not need to approve the same contact setup again.
- an invitation can be forwarded before use. its holder must not be
  treated as a verified real-world person solely because they used it.
- contact identity checks remain part of the security design. a successful
  protocol exchange must not be shown as completed human verification.
- stored invitation data and setup state follow the encrypted-storage
  requirement. do not write invitation secrets to plaintext files or logs.
- this decision covers contact setup. it does not define permission to
  invite a contact into an existing group.

## remaining design work

- invitation encoding, authenticated fields, and identity key binding.
- local state that enforces one-time use despite retries or server replay.
- expiry, cancellation, failed setup, and recovery after a crash.
- behavior when the inviter or recipient is offline.
- write permissions and the exchange of return delivery information.
- the relation between invitation use and MLS KeyPackage use.
- how the first direct-chat MLS group is created and joined.
- how users compare identity fingerprints before trusting a contact.

## verification requirements

- one invitation establishes at most one contact across retries and
  restarts; a second identity cannot reuse a completed invitation.
- repeated setup does not create duplicate chat entries.
- malformed or changed setup data does not create an accepted contact.
- successful setup needs no second user approval.
- contact setup does not mark the peer as verified by a person.
- invitation secrets and setup state are not stored in plaintext.

these are requirements for the implementation plan, not completed tests.

## links and references

- [project architecture](../../PROJECT.md)
- [one incoming queue per client](0001-single-client-inbox.md)
