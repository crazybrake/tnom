# chat mirrors through clients

## status

an idea for discussion, from the owner on 2026-11-13. it is not a plan
and not a decision. it is a candidate for step 5 (replication) of the
[gateways design][gateways].

## the idea

gateways are run by different, unrelated people, not by one center.
they never talk to each other. clients connect to each gateway that
their chats use, so clients can also carry the records of one chat to
more than one gateway.

- a chat lives on a main log and on mirrors at other gateways. the list
  of its gateways is in the MLS group context, signed by the members,
  so no gateway can change it.
- each record goes to the main log first; the main log sets the order.
  then a client copies it to each mirror.
- when the main gateway dies, the members make the next mirror of the
  list the main log, by a rule that each member applies the same way.

## the variant of the owner

the owner thinks of a simpler model (2026-11-13):

- a client works with the gateway of its invitation, as today.
- the sync to other gateways comes later, not in real time.
- when a gateway dies, its clients move to a new gateway, by an
  automatic step or by hand (open).
- some data can be lost: the records that reached only the dead
  gateway before a sync. the owner accepts this risk for the idea.

this is an idea to think about, not a decision.

## what it gives

- no single point of failure or of pressure: a chat with mirrors at
  three operators lives while one of them lives.
- a hostile operator shows: clients read the same chat from several
  gateways, and the hash chain of the group log already finds a gateway
  that shows another or an incomplete history. to hide a record, the
  operators must agree with each other. nobody can forge a record,
  because MLS signs it.
- no directory of gateways: people find gateways through people, by
  access invitations. a directory would make a center again.

## open problems

- order: there is one main log, and the change of the main log needs a
  rule that all members apply the same way, with records that only the
  dead gateway got.
- metadata: each mirror sees that the chat exists, its size, and the
  times of its records. more operators mean more observers.
- access: each mirror needs a registration of at least one member, and
  its tokens.
- traffic: the upload of a client grows with the number of mirrors.

## links and references

- [gateways design][gateways]
- [access design][access]
- [Meshtastic bridge note](meshtastic-bridge.md)

[gateways]: ../superpowers/specs/2026-11-13-gateways-design.md
[access]: ../superpowers/specs/2026-11-13-gateways-access-design.md
