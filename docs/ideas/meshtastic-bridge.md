# bridge to a Meshtastic mesh

## status

an idea for discussion, from the owner on 2026-11-13. it is not a plan, not
a backlog item, and not a decision. the numbers about Meshtastic come from
memory and must be checked before any design.

## two meanings

### Meshtastic as a transport for our protocol

this does not work in practice:

- a LoRa packet of Meshtastic carries about 200 bytes of payload, at a few
  kbit/s, with a duty cycle limit in the ISM bands.
- a short MLS application message is some hundred bytes with headers.
  commits, welcomes, and key packages are kilobytes and grow with the
  group.
- a device add or a group join would take minutes of air time and fill the
  mesh. messages up to 32 KiB are not possible.
- at most, tiny texts of a direct chat could go over the mesh, if the chat
  and its keys were made on a normal network first.

### a bridge between the two networks

this is realistic:

- a person runs a bridge: a Meshtastic node and our client. a node of the
  mesh shows as a contact or a member of a chat, and the bridge moves text
  in both directions.
- the trust boundary must be honest: end-to-end encryption ends at the
  bridge. the bridge decrypts the Meshtastic traffic (the channel PSK or
  their PKI for direct messages) and encrypts it again in MLS. the bridge
  sees all text.
- the client marks such a contact: "via bridge NAME, not end-to-end". the
  verification code and the identity check reach only the bridge.

## fit with the gateways design

the [gateways design][gateways] has independent gateways in one profile,
each with its own trust. a bridge is one more kind of gateway, with an
explicit trust boundary. so the bridge belongs after the design and the
code of gateways.

## questions to discuss

- who runs the bridge: the person, a group owner, or a third party;
- how a chat shows that one member is behind a bridge;
- how names and identities of mesh nodes map to our members;
- rate limits from the air time, and what the bridge does with a long
  message;
- legal limits of encryption and relays in each radio band.

## links and references

- [gateways design][gateways]
- [threat model](../threat-model.md)
- Meshtastic project documentation (check the packet size, the encryption,
  and the MQTT bridge before a design)

[gateways]: ../superpowers/specs/2026-11-13-gateways-design.md
