# gateways, invitations, and future recovery

## status

product decisions from the owner discussion on 2026-11-13, recorded for
future work. this is not an implementation plan or a description of
shipped behavior. open mechanisms need a design before code changes.

the owner approved automatic full access by invitation, independent
gateways in one client, server-enforced limits, and the trust model.
temporary chats and recovery are included with the unresolved choices
marked below. implementation order is a proposal, not an owner decision.

## intent

a person opens an invitation and can communicate without asking the
operator for an enrollment secret, address, port, or TLS pin. the same
client can use invitations from independent servers. future Tor support
must fit this model without changing the chat protocol.

## agreed product model

### invitations and full access

- an invitation supplies connection details and the means to obtain
  full access to its gateway automatically.
- the recipient can create chats and invite other people on that
  gateway. no later server code is required for these actions.
- a direct invitation opens a chat with its creator.
- a group invitation opens that group only. it does not also create a
  direct chat with the inviter. a group is one chat.
- existing group admission rules still apply: a one-time invitation
  admits once; a reusable group link needs approval.
- full service access does not grant extra roles in a group.

the earlier backlog idea of a join-only profile is not the final target:
its requirement for a later server code conflicts with this decision.
reusing the device-link reply-log pattern remains an implementation
option, not a selected enrollment protocol.

### one profile and independent gateways

- one local profile can use several gateways at the same time.
- gateways need no connection to each other. the client connects to
  each one that its chats use.
- chats appear in one list. connection and access state belong to the
  relevant gateway and chat, not one global server for the profile.
- each chat uses one gateway in the initial model. moving or replicating
  an individual chat across independent gateways is separate work.
- a gateway failure affects its chats, not chats on other gateways.
- the first gateway is the default for new chats. the user can change
  the default or select another gateway for a new chat.
- the profile keeps a list of gateways (local ID, endpoint, pin, access,
  shown name), and each chat refers to one entry. the pin, not the
  endpoint, tells two gateways apart. a join by invitation finds the
  gateway by the pin of the code or adds it. a gateway belongs to the
  chat, not to a person: all members of a group use the gateway of the
  group (owner discussion 2026-11-13).
- the chat list shows no gateway mark. the Info of a chat names its
  gateway, and the connection state shows per gateway (owner decision
  2026-11-13).

### server-enforced limits

the default is 1000 chats per user on each gateway. it is not 1000 across
the local profile, and not 1000 shared by all users of a gateway. the
personal saved-messages chat does not count toward this limit.

the gateway must enforce the limit. a modified client must not bypass
it by omitting a local check. counting chats does not bound stored bytes
or message traffic; overall storage and load limits remain separate.

what counts as one server user, and how to enforce this without linking
their chats, are open security design questions. this decision does not
approve a global user ID, a chat-membership directory, or a way to prove
that separate profiles belong to the same human.

### temporary contact from a group

a member can start a temporary private conversation with another member
of a group. it can carry a direct-chat invitation or a short discussion.
the existing contact-request idea lets the receiver accept or ignore the
request. the private chat uses new keys.

the owner wants the temporary chat to disappear with its local history
after a fixed time, and suggested 24 hours. it must not become a permanent
extra dialog just because two group members spoke once.

proposed details, still to confirm:

- start the 24 hours when the receiver accepts, not when asked;
- show the deadline to both participants; messages do not extend it;
- allow either participant to end the conversation early;
- remove an expired chat before showing history on a returning device;
- expire its server data as well as its client view;
- count an open temporary chat toward the per-gateway user limit;
- open a fresh permanent chat if a direct invitation is accepted, while
  the temporary chat keeps its original expiry and history lifetime.

the owner has not selected conversion of a temporary chat into a
permanent chat. deletion cannot erase copies a participant saved outside
the client.

## trust boundaries

an invitation does not make its gateway operator trustworthy. distinguish
the source of an invitation, the identity of its gateway, and the keys
of its chat participants. a TLS pin or onion address authenticates a
service identity, not the good conduct of its operator.

- the gateway stores and delivers encrypted records. it must not receive
  the private keys needed to decrypt chat content.
- opening an invitation authorizes the connection and setup it needs.
  automatic setup must still validate the code and service identity.
- a new gateway receives no list of other gateways or chats, profile
  secrets, or saved-message history unrelated to that gateway.
- gateway credentials are independent. do not add one public user ID
  shared by all gateways.
- an invitation cannot disable key checks or permit a direct-network
  fallback from Tor.
- show gateway information in chat properties. changing the gateway or
  its key needs authenticated handling, not silent acceptance.

an operator can deny service, delay or remove records, and observe the
traffic it handles. history checks have the limits in the current
protocol; they cannot force delivery or detect every omission. neither
Tor nor anonymous authorization alone guarantees freedom from traffic
correlation. an authorized participant can disclose their own plaintext.

strict per-user chat accounting can expose links between chats. the
quota protocol must address this conflict explicitly. anonymous tokens
are a candidate, not a proven solution for active-chat accounting,
release of quota, or prevention of repeated registration.

## approaches discussed

the selected product approach is full access through invitations and
direct client connections to independent gateways. a manual enrollment
step has poor onboarding ergonomics. a join-only profile does not meet
the owner's requirement to create chats and invite others immediately.

two access mechanisms remain candidates:

- limited capabilities with a defined issue and renewal policy: less
  permanent user state, but harder individual accounting and revocation;
- a gateway-specific access credential used to obtain capabilities:
  easier renewal and account control, but possible links between chats
  unless issuance and use are separated with a reviewed protocol.

neither mechanism is selected. sharing the existing common enrollment
secret in every invitation is not the proposed solution.

federation is unnecessary for the selected client model. clustering one
gateway and moving chats between unrelated gateways are distinct tasks.

## backup, replication, and migration

the owner requested these directions; the recovery policy is still open.
the proposed unit of recovery is a gateway's identity and complete
consistent state, rather than messages alone.

include encrypted records, IDs, sequence state, access rights, invitation
state, future quota accounting, deletion and expiry state, configuration,
and the material needed to unlock the encrypted store. retain the TLS
identity and, for Tor, the onion-service identity when moving the same
gateway. encryption and protected key storage apply to backup artifacts.

distinguish three proposals:

1. backups: keep consistent encrypted snapshots in a separate failure
   domain, with retention and tested restore procedures;
2. planned migration: stop writes, transfer the final consistent state,
   disable the old writer, and start the same gateway on the new host;
3. replication: keep a standby up to date and prevent both machines from
   accepting writes independently after a network failure.

a replica also copies accidental deletion, so retain backups separately.
a live SQLCipher database needs a supported consistent backup method;
copying only its main file during writes is not a sufficient procedure.
verify that any chosen export path preserves encryption.

an old backup can lack records, group changes, and invitation uses that
clients already observed. do not resume as though that older state were
current or silently reuse lost sequence positions. define rollback
recovery before claiming transparent restore. a server backup cannot
restore lost client MLS secrets.

restore must not revive expired temporary chats. define how deletion and
expiry interact with backup retention; live deletion alone does not erase
older snapshots.

## open decisions before implementation

- when full access is issued for a group link awaiting approval, and
  what expiry or revocation of the invitation does to access already
  issued; do not silently equate group removal with service revocation;
- the access protocol, its revocation rules, and its protection against
  replay, leaked invitations, and repeated enrollment;
- whether the limit counts created chats, active memberships, or another
  resource; how pending joins, archived chats, deletion, device linking,
  and saved-message exceptions affect accounting;
- the privacy-preserving definition of a user on one gateway and the
  required metadata guarantees for quota checks;
- temporary-chat timing and permanent-chat transition details above;
- where saved messages and device synchronization live across gateways;
- how clients learn an authorized address or key change;
- allowed downtime and data loss after an acknowledged server write;
- recovery from an old snapshot, replica promotion, unlock of a standby,
  backup retention, and expiry enforcement after restore.

## proposed work order

1. settle access and quota privacy requirements together, then design
   invitations and multi-gateway profile state;
2. implement automatic onboarding and independent gateway connections;
3. add temporary group contact with explicit expiry semantics;
4. add tested backup and planned gateway migration;
5. add replication after recovery guarantees are chosen and measure
   load before selecting a distributed storage design.

Tor remains a transport milestone as specified in the project. preserve
typed endpoint support and the no-fallback rule throughout this work.
this order does not authorize code changes or replace active plans.

## links and references

- [backlog](../../backlog.md)
- [project](../../../PROJECT.md)
- [protocol](../../protocol.md)
- [storage](../../storage.md)
- [threat model](../../threat-model.md)
- [chat identities](../../adr/0004-identity-and-log-for-each-chat.md)
- [Tor onion services][tor]
- [SQLite backup API][backup]
- [Privacy Pass architecture][privacy-pass]

[tor]: https://community.torproject.org/onion-services/overview/
[backup]: https://sqlite.org/backup.html
[privacy-pass]: https://www.rfc-editor.org/rfc/rfc9576.html
