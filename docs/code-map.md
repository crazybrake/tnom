# code map

## status

this map gives one line for each source module of the workspace. use it to
find the file of a task without a search through the code. the
[feature map](features.md) gives the rules and the tests of each feature;
this map gives the place of each module. update it in the same change that
adds, removes, or moves a module. the state is of 2026-11-21.

## crates and executables

the dependencies go in one direction: `im-token` -> `im-wire` -> `im-core`
-> `im-net` -> `im-app` -> `im-tui`, `im-gui`. `im-server` uses `im-token`,
`im-wire`, `im-core`, `im-net`, and `im-cli`. the two clients also use
`im-cli`. `im-app` uses `im-server` only in its tests.

| crate | role | executable |
| --- | --- | --- |
| `im-wire` | wire types, frames, code envelope, voucher, key list | none |
| `im-token` | VOPRF access tokens (RFC 9497) | none |
| `im-core` | profile vault, MLS, groups, client library | none |
| `im-net` | TCP, pinned TLS, the remote mailbox | none |
| `im-server` | the log service, access, vouchers, statistics | `imd` |
| `im-app` | state, commands, and worker that both clients share | none |
| `im-cli` | options, logs, exit codes, password input | none |
| `im-tui` | terminal client | `im` |
| `im-gui` | macOS GUI client (GPUI) | `im-gui` |
| `im-evidence` | tests across crates, with a real server | none |

## im-wire

- `lib.rs`: `Request`, `Operation`, answers, frames, `MAX_ANSWER`.
- `envelope.rs`: one envelope for each `im:` code (contact, link, voucher).
- `voucher.rs`: the voucher code: endpoint, TLS pin, and a right.
- `keylist.rs`: the signed list of the token keys of a gateway.

## im-token

- `lib.rs`: VOPRF tokens, ristretto255-SHA512.

## im-core

- `brand.rs`: the only definition of the product names.
- `paths.rs`: default profile places of the client and the server.
- `vault.rs`: the encrypted profile store (SQLCipher), records.
- `profile_lock.rs`: one client for each profile.
- `logging.rs`: log support with no log writer.
- `codes.rs`: the magic check that all readers of codes share.
- `server_code.rs`: the old server code `ims1:`.
- `mailbox.rs`: the `Mailbox` trait and `ServiceError`.
- `mls.rs`: the OpenMLS provider and codec.
- `identity/mod.rs`: the verification code of a chat.
- `identity/symbols.rs`: verification symbols and request codes.
- `chat_crypto/mod.rs`: MLS for direct chats.
- `chat_crypto/group.rs`: group commits, removals, leave proposals.
- `chat_crypto/self_group.rs`: the self group of the own devices.
- `group/mod.rs`: an identity and a server log for each chat.
- `group/identity.rs`: `MemberId` and the signer of one chat.
- `group/extension.rs`: `GroupState`, roles, rights, invitation records.
- `group/rules.rs`: the pure checks of a commit before a merge.
- `group/contact.rs`: invitation codes, join requests, refusals.
- `group/link_code.rs`: the link code of a new device and its SAS.
- `group/device.rs`: the binding of a device leaf to a person root.
- `group/self_state.rs`: the device list of the self group.
- `client.rs`: `Client`, `Problem`, `Setup`, the public client API.
- `client/state.rs`: the stored `State` and its old forms.
- `client/sync.rs`: sync of the logs and the answers to requests.
- `client/sync/own_device.rs`: records of an own device.
- `client/group.rs`: create, invite, approve, and the group sync.
- `client/join.rs`: one durable attempt to join a group.
- `client/asks.rs`: asks for access inside a chat.
- `client/names.rs`: own names, aliases, group titles.
- `client/delete.rs`: message deletion.
- `client/chain.rs`: the hash chain over a group log.
- `client/gateway.rs`: the gateways of a profile.
- `client/gateways.rs`: one mailbox for each gateway.
- `client/tokens.rs`: the token stock, payment of a log, refill.
- `client/keycheck.rs`: the key list of a gateway against the peers.
- `client/devices.rs`: link of a new device to the self group.
- `client/transfer.rs`: the primary brings a new device into each chat.
- `client/adopt.rs`: a device brings the primary into its chat.

## im-net

- `tls.rs`: pinned TLS (rustls).
- `connector.rs`: `Connector`, `Channel`, `TlsConnector`.
- `resolver.rs`: name resolution of an endpoint.
- `deadline.rs`: time limits of a connection.
- `mailbox.rs`: `RemoteMailbox`, the client side of the service.

## im-server

- `main.rs`: the `imd` executable and its options (README, section "usage",
  gives each option).
- `lib.rs`: `QueueService`, logs, requests, and the server features.
- `access.rs`: registrations, rights, token keys, spent sets.
- `voucher.rs`: a re-export of the voucher code of `im-wire`.
- `stats.rs`: daily counters and totals in `stats.json`.

## im-app

- `lib.rs`: the application layer, with no terminal types.
- `state.rs`: `State`, phases, panels, notices.
- `action.rs`: `Action`, each user operation.
- `commands.rs`: slash commands, their parser, and the code warning.
- `session.rs`: `Session`: state and the worker, ordered commands.
- `worker.rs`: the worker thread that calls the client library.
- `view.rs`: the state of one window: open chat, search, panel.
- `onboard.rs`: first start from a link code, for both clients.
- `history.rs`: the input history of one chat, in memory only.
- `search.rs`: case-insensitive search hits.
- `text.rs`: safe terminal text and the shared lines of the screens.
- `time.rs`: local date and time of a message.

## im-cli

- `args.rs`: options of the executables.
- `logging.rs`: the log writer.
- `exit.rs`: exit codes.
- `password.rs`: password input.

## im-tui

- `main.rs`: the `im` executable.
- `app.rs`: the event loop: input, session, and view.
- `setup.rs`: the first-start wizard.
- `keys.rs`: the key map.
- `composer.rs`: the composer text and its edits.
- `terminal.rs`: the terminal guard and its restore.
- `clipboard.rs`: copy of an invitation code after a key press.
- `view/mod.rs`: draws the state; it holds no application rules.
- `view/frame.rs`: the frame and the cut of text to cells.
- `view/feed.rs`: the message feed and its scroll.
- `view/panels.rs`: the chat picker and the other panels.
- `view/forms.rs`: the forms of the first start and of a join.

## im-gui

the crate body exists only on macOS. `model/` is pure and has no GPUI
types; `views/`, `bridge.rs`, and `main.rs` use GPUI.

- `main.rs`: the `im-gui` executable.
- `bridge.rs`: `Bridge`, the app session for the views.
- `assets.rs`: the icons.
- `platform/`: the Keychain with Touch ID (`macos.rs`, `fake.rs`).
- `model/unlock.rs`: the first start and unlock as a state machine.
- `model/chats.rs`, `feed.rs`, `header.rs`, `banners.rs`: rows of the list,
  the feed, the header, and the banners.
- `model/composer.rs`: the composer text and the secret checks.
- `model/keys.rs`: what a key does in a focus zone.
- `model/layout.rs`: which panels a window shows at a width.
- `model/members.rs`: group members, the sections the rights allow.
- `model/chat_menu.rs`, `menu.rs`: the chat menu and the message menu.
- `model/verify.rs`, `qr.rs`, `avatar.rs`: verification rows, the QR code,
  the avatar.
- `model/settings.rs`: GUI settings next to the profile, no secrets.
- `model/fixtures.rs`: chat values for the model tests.
- `views/root.rs`, `shell.rs`, `shell_keys.rs`, `windows.rs`: the window
  content, the main window, its keys, the secondary windows.
- `views/onboarding.rs`: draws the first start and unlock.
- `views/sidebar.rs`, `feed.rs`, `header.rs`, `composer.rs`, `search.rs`:
  the chat list, the feed, the header, the composer, the search bar.
- `views/info.rs`, `group_info.rs`, `verify.rs`: the Info panel, its group
  part, the verification sheet.
- `views/new_chat.rs`: the "+ New" menu, the contact code and its QR code.
- `views/devices.rs`: the Devices window and the code warning switch.
- `views/chat_menu.rs`, `toast.rs`, `about.rs`, `theme.rs`: the chat menu,
  the toasts, the About window, sizes and colors.

## tests

- `crates/*/tests/`: integration tests of each crate.
- `crates/im-evidence/tests/`: tests across crates, with a real server and
  real clients.
- `scripts/prove_first_chat.py`: the terminal proof in PTYs.
- `tests/linux/Dockerfile`: the Linux build check.
- `tools/gui-stand/`: the GUI check with live data.

## documents

- `README.md`: for people: status, build, usage. not a task guide.
- `docs/features.md`: features, their rules, code, and tests.
- `docs/protocol.md`, `storage.md`, `threat-model.md`, `standards.md`: the
  reference documents.
- `docs/backlog.md`: open work with no plan. `BUGS.md`: open defects found
  on live devices.
- `docs/superpowers/specs/`, `plans/`: designs and plans by date.
- `docs/adr/`: decision records.
- `docs/evidence/`: evidence of the first stages. `runs/` is generated.
- `docs/ideas/`: ideas with no decision.
- `docs/handoff.md`: the project before the code. not the current state.

## links and references

- [project instructions](../AGENTS.md)
- [feature map](features.md)
- [backlog](backlog.md)
