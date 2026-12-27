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
`im-cli`. `im-tor` uses `im-core` and `im-net`; `im-app` uses it (not on
iOS). `im-app` uses `im-server` only in its tests.

| crate | role | executable |
| --- | --- | --- |
| `im-wire` | wire types, frames, code envelope, voucher, key list | none |
| `im-token` | VOPRF access tokens (RFC 9497) | none |
| `im-core` | profile vault, MLS, groups, client library | none |
| `im-net` | TCP, pinned TLS, the remote mailbox, the onion path | none |
| `im-tor` | Tor of the clients (Arti), bridges, the loopback pipe | none |
| `im-server` | the log service, access, vouchers, statistics | `tnomd` |
| `im-app` | state, commands, and worker that both clients share | none |
| `im-cli` | options, logs, exit codes, password input | none |
| `im-tui` | terminal client | `tnom` |
| `im-gui` | macOS GUI client (GPUI) | `tnom-gui` |
| `im-evidence` | tests across crates, with a real server | none |
| `tnom-load` (`tools/load`) | load and crash tests: `server.rs` (`tnomd` control), `relay.rs` (TCP relay), `setup.rs` (people and chats), `client.rs` (client with no screen), `check.rs` (histories and vaults), `run1.rs` (timetable and crashes), `sample.rs` (CPU, memory, files), `report.rs` (run 1 report); run 2, a protocol driver on tokio (`run2.rs`, its TLS connection and token setup in `conn.rs`); [usage](../tools/load/README.md) | `tnom-load` |

## im-wire

- [`lib.rs`](../crates/im-wire/src/lib.rs): `Request`, `Operation`,
  answers, frames, `MAX_ANSWER`.
- [`envelope.rs`](../crates/im-wire/src/envelope.rs): one envelope for each
  `tnom:` code (contact, link, voucher).
- [`voucher.rs`](../crates/im-wire/src/voucher.rs): the voucher code:
  endpoint, TLS pin, and a right.
- [`keylist.rs`](../crates/im-wire/src/keylist.rs): the signed list of the
  token keys of a gateway.

## im-token

- [`lib.rs`](../crates/im-token/src/lib.rs): VOPRF tokens,
  ristretto255-SHA512.

## im-core

- [`brand.rs`](../crates/im-core/src/brand.rs): the only definition of the
  product names.
- [`paths.rs`](../crates/im-core/src/paths.rs): default profile places of
  the client and the server.
- [`client/backup.rs`](../crates/im-core/src/client/backup.rs): the content
  of an archive, and the chats of an earlier backup in the vault
- [`client/backup_state.rs`](../crates/im-core/src/client/backup_state.rs):
  the backup keys and folder of a device, the reminders, the events between
  own devices, and when a new copy of the keys is due (`refresh_copy`)
- [`client/key_copy.rs`](../crates/im-core/src/client/key_copy.rs): the
  copy of the root keys and log tokens for each archive, and its seal
- [`client/kept.rs`](../crates/im-core/src/client/kept.rs): the chats that
  do not live here and stay in the next copies of the keys
- [`client/restore.rs`](../crates/im-core/src/client/restore.rs): the
  restore of an archive with the profile that comes back, the read-only
  chats, and their way into live chats
- [`backup/file.rs`](../crates/im-core/src/backup/file.rs): the format of
  an archive file: the header and the sealed parts
- [`backup/words.rs`](../crates/im-core/src/backup/words.rs): the recovery
  key of a backup as 24 words, and the keys that come from it
- [`vault.rs`](../crates/im-core/src/vault.rs): the encrypted profile store
  (SQLCipher), records.
- [`profile_lock.rs`](../crates/im-core/src/profile_lock.rs): one client
  for each profile.
- [`logging.rs`](../crates/im-core/src/logging.rs): log support with no log
  writer.
- [`codes.rs`](../crates/im-core/src/codes.rs): the magic check that all
  readers of codes share.
- [`time.rs`](../crates/im-core/src/time.rs): the local date and time of a
  timestamp, for the texts of the core and of the clients.
- [`server_code.rs`](../crates/im-core/src/server_code.rs): the old server
  code `ims1:`.
- [`mailbox.rs`](../crates/im-core/src/mailbox.rs): the `Mailbox` trait and
  `ServiceError`.
- [`mls.rs`](../crates/im-core/src/mls.rs): the OpenMLS provider and codec.
- [`identity/mod.rs`](../crates/im-core/src/identity/mod.rs): the
  verification code of a chat.
- [`identity/symbols.rs`](../crates/im-core/src/identity/symbols.rs):
  verification symbols and request codes.
- [`chat_crypto/mod.rs`](../crates/im-core/src/chat_crypto/mod.rs): MLS for
  direct chats.
- [`chat_crypto/group.rs`](../crates/im-core/src/chat_crypto/group.rs):
  group commits, removals, leave proposals.
- [`chat_crypto/bring_back.rs`](../crates/im-core/src/chat_crypto/bring_back.rs):
  the commit that brings a person back, and its check.
- [`chat_crypto/self_group.rs`](../crates/im-core/src/chat_crypto/self_group.rs):
  the self group of the own devices.
- [`group/mod.rs`](../crates/im-core/src/group/mod.rs): an identity and a
  server log for each chat.
- [`group/identity.rs`](../crates/im-core/src/group/identity.rs):
  `MemberId` and the signer of one chat.
- [`group/extension.rs`](../crates/im-core/src/group/extension.rs):
  `GroupState`, roles, rights, invitation records.
- [`group/rules.rs`](../crates/im-core/src/group/rules.rs): the pure checks
  of a commit before a merge.
- [`group/contact.rs`](../crates/im-core/src/group/contact.rs): invitation
  codes, join requests, refusals.
- [`group/link_code.rs`](../crates/im-core/src/group/link_code.rs): the
  link code of a new device and its SAS.
- [`group/device.rs`](../crates/im-core/src/group/device.rs): the binding
  of a device leaf to a person root, with the number and kind of a link.
- [`group/self_state.rs`](../crates/im-core/src/group/self_state.rs): the
  device list of the self group.
- [`client.rs`](../crates/im-core/src/client.rs): `Client`, `Problem`,
  `Setup`, the public client API.
- [`client/state.rs`](../crates/im-core/src/client/state.rs): the stored
  `State` and its old forms.
- [`client/sync.rs`](../crates/im-core/src/client/sync.rs): sync of the
  logs and the answers to requests.
- [`client/sync/own_device.rs`](../crates/im-core/src/client/sync/own_device.rs):
  records of an own device.
- [`client/group.rs`](../crates/im-core/src/client/group.rs): create,
  invite, approve, and the group sync.
- [`client/join.rs`](../crates/im-core/src/client/join.rs): one durable
  attempt to join a group.
- [`client/asks.rs`](../crates/im-core/src/client/asks.rs): asks for access
  inside a chat.
- [`client/return_record.rs`](../crates/im-core/src/client/return_record.rs):
  the request (`IMRQ`) and the answer (`IMRA`) of a return.
- [`client/bring_back.rs`](../crates/im-core/src/client/bring_back.rs): a
  member brings a lost person back: the kept requests, the wait, the
  commit, the answer; [`hooks.rs`][return-hooks] stands in for the restored
  client and makes false answers in tests.
- [`client/comeback.rs`](../crates/im-core/src/client/comeback.rs): the
  restored client comes back into its chats: the requests, the answers, the
  join, and the work after it.
- [`client/names.rs`](../crates/im-core/src/client/names.rs): own names,
  aliases, group titles.
- [`client/history.rs`](../crates/im-core/src/client/history.rs): the
  history of a chat, a shared list that a change copies once, and its
  chunks in the vault.
- [`client/history_move.rs`](../crates/im-core/src/client/history_move.rs):
  the move of the history of each chat to an own device through a transfer
  log; the sealed parts.
- [`client/tree_object.rs`](../crates/im-core/src/client/tree_object.rs):
  the tree of a large group out of its welcome: the sealed parts in a
  transfer log, the `IMW3` welcome, the upload and the read.
- [`client/watch.rs`](../crates/im-core/src/client/watch.rs): what a client
  watches: `watch_plan`, `watch_mailbox`.
- [`client/tor.rs`](../crates/im-core/src/client/tor.rs): the Tor bridges
  of a profile (`Bridges`, record `tor/bridges`) and their check.
- [`client/saved.rs`](../crates/im-core/src/client/saved.rs): saved
  messages, the local chat of notes to self, and its self events.
- [`client/own_data.rs`](../crates/im-core/src/client/own_data.rs): the own
  data of a chat for the other own devices (names, marks, the read marker)
  in the self event `data`; the later record of the self log wins.
- [`client/appearance.rs`](../crates/im-core/src/client/appearance.rs):
  device-local GUI colors and last group-server fingerprint in the
  encrypted profile.
- [`client/delete.rs`](../crates/im-core/src/client/delete.rs): message
  deletion.
- [`client/chain.rs`](../crates/im-core/src/client/chain.rs): the hash
  chain over a group log.
- [server aliases](../crates/im-core/src/client/gateway_alias.rs): local
  key-bound server display names, compatibility migration, and guarded
  local removal.
- [`client/gateway.rs`](../crates/im-core/src/client/gateway.rs): the
  gateways of a profile, pinned `ServerKey`, and legacy storage-slot
  lookup.
- [`client/gateways.rs`](../crates/im-core/src/client/gateways.rs): one
  mailbox for each gateway.
- [`client/tokens.rs`](../crates/im-core/src/client/tokens.rs): the token
  stock, payment of a log, refill.
- [`client/keycheck.rs`](../crates/im-core/src/client/keycheck.rs): the key
  list of a gateway against the peers.
- [`client/devices.rs`](../crates/im-core/src/client/devices.rs): link of a
  new device to the self group.
- [`client/direct_tokens.rs`](../crates/im-core/src/client/direct_tokens.rs):
  the rotation of the tokens of a direct chat after a device removal or the
  return of a person, and the `DirectAccess` record that gives them to the
  other leaves.
- [`client/transfer.rs`](../crates/im-core/src/client/transfer.rs): the
  primary brings a new device into each chat.
- [`client/adopt.rs`](../crates/im-core/src/client/adopt.rs): a device
  brings the primary into its chat.

## im-net

- [`tls.rs`](../crates/im-net/src/tls.rs): pinned TLS (rustls).
- [`connector.rs`](../crates/im-net/src/connector.rs): `Connector`,
  `Channel`, `TlsConnector`.
- [`resolver.rs`](../crates/im-net/src/resolver.rs): name resolution of an
  endpoint.
- [`deadline.rs`](../crates/im-net/src/deadline.rs): time limits of a
  connection.
- [`mailbox.rs`](../crates/im-net/src/mailbox.rs): `RemoteMailbox`, the
  client side of the service.
- [`onion.rs`](../crates/im-net/src/onion.rs): `OnionDialer`, `TorStatus`,
  `BOOTSTRAP_WAIT`, the Tor folders of a profile.

## im-tor

- [`ios.rs`](../crates/im-tor/src/ios.rs): unmanaged Arti PT endpoints and
  the native transport lease on iOS.

- [`lib.rs`](../crates/im-tor/src/lib.rs): `ArtiDialer`, the Tor of a
  client on its own runtime; the folder of the bridge programs.
- [`bridges.rs`](../crates/im-tor/src/bridges.rs): the Arti configuration
  of the bridges and their programs.
- [`pipe.rs`](../crates/im-tor/src/pipe.rs): a Tor stream as a loopback
  `TcpStream`.
- [`snowflake.txt`](../crates/im-tor/snowflake.txt): the built-in Snowflake
  bridge lines.
- [`tests/live.rs`](../crates/im-tor/tests/live.rs): ignored tests on the
  real Tor network.

## im-server

- [`main.rs`](../crates/im-server/src/main.rs): the `tnomd` executable and
  its options ([usage](usage.md#options-of-the-programs) gives each
  option).
- [`lib.rs`](../crates/im-server/src/lib.rs): `QueueService`, logs,
  requests, and the server features.
- [`net.rs`](../crates/im-server/src/net.rs): the async connection layer of
  `tnomd` (tokio): tasks, TLS, frames, the wait of `watch`, the limits.
- [`schema.rs`](../crates/im-server/src/schema.rs): the schema version of
  the server database and its steps.
- [`objects.rs`](../crates/im-server/src/objects.rs): large objects: the
  transfer log, its limits (`StoreSettings`), and its removal after 7 days.
- [`access.rs`](../crates/im-server/src/access.rs): registrations, rights,
  token keys, spent sets.
- [`voucher.rs`](../crates/im-server/src/voucher.rs): a re-export of the
  voucher code of `im-wire`.
- [`stats.rs`](../crates/im-server/src/stats.rs): daily counters and totals
  in `stats.json`.

## im-app

- [`connections.rs`](../crates/im-app/src/connections.rs): independent
  transport dials, cancellation, private streams, and dial backoff.

- [`native_settings.rs`](../crates/im-app/src/native_settings.rs): native
  Settings presentation, source-bound authorization, and worker results.
- [`native_settings/codec.rs`](../crates/im-app/src/native_settings/codec.rs):
  bounded JSON snapshots, request validation, and source-bound list pages.

- [`lib.rs`](../crates/im-app/src/lib.rs): the application layer, with no
  terminal types.
- [`state.rs`](../crates/im-app/src/state.rs): `State`, phases, panels,
  notices, and caller-bound asynchronous invitation output.
- [`backup.rs`](../crates/im-app/src/backup.rs): writes the archives in a
  thread and keeps the last two files
- [`action.rs`](../crates/im-app/src/action.rs): `Action`, each user
  operation.
- [`commands.rs`](../crates/im-app/src/commands.rs): slash commands, their
  parser, and the code warning.
- [`completion.rs`](../crates/im-app/src/completion.rs): what can come next
  in a typed command.
- [`session.rs`](../crates/im-app/src/session.rs): `Session`: state and the
  worker, ordered commands.
- [`worker.rs`](../crates/im-app/src/worker.rs): the worker thread that
  calls the client library.
- [`servers.rs`](../crates/im-app/src/servers.rs): explicit operation
  target selection, eligibility, availability, and invitation budget.
- [`tor.rs`](../crates/im-app/src/tor.rs): the Tor of the worker: made on
  the first onion connection, stopped at a new bridge choice and at lock.
- [`watcher.rs`](../crates/im-app/src/watcher.rs): the watchers of a
  profile: a thread for each server with `watch-v1` that waits on `watch`
  and wakes the worker.
- [`state/personal_invitation.rs`](../crates/im-app/src/state/personal_invitation.rs):
  personal invitation request ownership, dismissal, and scoped output.
- [`view.rs`](../crates/im-app/src/view.rs): the state of one window: open
  chat, search, panel.
- [`onboard.rs`](../crates/im-app/src/onboard.rs): first start from a link
  code, for both clients.
- [`history.rs`](../crates/im-app/src/history.rs): the input history of one
  chat, in memory only.
- [`recovery.rs`](../crates/im-app/src/recovery.rs): the check of a new
  recovery key, the texts of the backups, and the texts of a return
  (`RETURN_GUIDE`, `return_status`, `return_line`)
- [`search.rs`](../crates/im-app/src/search.rs): case-insensitive search
  hits.
- [`sync_status.rs`](../crates/im-app/src/sync_status.rs): shared
  per-server connection and initial-history status text for all clients.
- [`text.rs`](../crates/im-app/src/text.rs): safe terminal text and the
  shared lines of the screens.
- [`time.rs`](../crates/im-app/src/time.rs): local date and time of a
  message; the code is in `im-core/src/time.rs`.

## im-cli

- [`args.rs`](../crates/im-cli/src/args.rs): options of the executables.
- [`logging.rs`](../crates/im-cli/src/logging.rs): the log writer.
- [`exit.rs`](../crates/im-cli/src/exit.rs): exit codes.
- [`password.rs`](../crates/im-cli/src/password.rs): password input.

## im-tui

- [`main.rs`](../crates/im-tui/src/main.rs): the `tnom` executable.
- [`app.rs`](../crates/im-tui/src/app.rs): the event loop: input, session,
  and view.
- [`setup.rs`](../crates/im-tui/src/setup.rs): the first-start wizard.
- [`keys.rs`](../crates/im-tui/src/keys.rs): the key map.
- [`composer.rs`](../crates/im-tui/src/composer.rs): the composer text and
  its edits.
- [`terminal.rs`](../crates/im-tui/src/terminal.rs): the terminal guard and
  its restore.
- [`clipboard.rs`](../crates/im-tui/src/clipboard.rs): copy of an
  invitation code after a key press.
- [`view/mod.rs`](../crates/im-tui/src/view/mod.rs): draws the state; it
  holds no application rules.
- [`view/frame.rs`](../crates/im-tui/src/view/frame.rs): the frame and the
  cut of text to cells.
- [`view/feed.rs`](../crates/im-tui/src/view/feed.rs): the message feed and
  its scroll.
- [`view/panels.rs`](../crates/im-tui/src/view/panels.rs): the chat picker
  and the other panels.
- [`view/forms.rs`](../crates/im-tui/src/view/forms.rs): the forms of the
  first start and of a join.

## im-gui

- [`model/preferences.rs`](../crates/im-gui/src/model/preferences.rs):
  serial background writer for native theme and iOS identity preferences;
  each caller owns its completion channel.

the crate body exists only on macOS. `model/` is pure and has no GPUI
types; `views/`, `bridge.rs`, and `main.rs` use GPUI.

- [`main.rs`](../crates/im-gui/src/main.rs): the `tnom-gui` executable.
- [`bridge.rs`](../crates/im-gui/src/bridge.rs): `Bridge`, the app session
  for the views.
- [`assets.rs`](../crates/im-gui/src/assets.rs): the icons.
- [phone scene mask](../crates/im-gui/src/phone_mask.rs): clips moving iOS
  surfaces and their children to the cached screen contour.
- [native screen contour](../apps/ios/native/ScreenMask.m): resolves public
  UIKit corner geometry and samples a blank continuous CALayer.

- [background notice model](../crates/im-gui/src/model/background.rs):
  in-memory baselines and generic alert decisions for unread incoming IDs.
- [`platform/`](../crates/im-gui/src/platform/): the Keychain with Touch ID
  (`macos.rs`, `fake.rs`).
- [`views/sync_status.rs`](../crates/im-gui/src/views/sync_status.rs): the
  connection/history strip and the button that opens Status.
- [phone theme](../crates/im-gui/src/views/phone_theme.rs): applies the
  coordinated phone palettes and saves System, Light, or Dark choices.
- [`model/unlock.rs`](../crates/im-gui/src/model/unlock.rs): the first
  start and unlock as a state machine.
- [`model/chats.rs`](../crates/im-gui/src/model/chats.rs),
  [`feed.rs`](../crates/im-gui/src/model/feed.rs),
  [`header.rs`](../crates/im-gui/src/model/header.rs),
  [`banners.rs`](../crates/im-gui/src/model/banners.rs): rows of the list,
  the feed, the header, and the banners.
- [`model/composer.rs`](../crates/im-gui/src/model/composer.rs): the
  composer text and the secret checks.
- [native document model](../crates/im-gui/src/model/native_input.rs):
  document tokens, revisions, and native edit ordering.
- [`model/keys.rs`](../crates/im-gui/src/model/keys.rs): what a key does in
  a focus zone.
- [`model/layout.rs`](../crates/im-gui/src/model/layout.rs): which panels a
  window shows at a width.
- [`model/members.rs`](../crates/im-gui/src/model/members.rs): group
  members, the sections the rights allow.
- [`model/chat_menu.rs`](../crates/im-gui/src/model/chat_menu.rs),
  [`menu.rs`](../crates/im-gui/src/model/menu.rs): the chat menu and the
  message menu.
- [`model/verify.rs`](../crates/im-gui/src/model/verify.rs),
  [`qr.rs`](../crates/im-gui/src/model/qr.rs),
  [`avatar.rs`](../crates/im-gui/src/model/avatar.rs): verification rows,
  the QR code, the avatar.
- [`model/settings.rs`](../crates/im-gui/src/model/settings.rs): GUI
  settings next to the profile, no secrets.
- [`model/fixtures.rs`](../crates/im-gui/src/model/fixtures.rs): chat
  values for the model tests.
- [`views/root.rs`](../crates/im-gui/src/views/root.rs),
  [`shell.rs`](../crates/im-gui/src/views/shell.rs),
  [`shell_keys.rs`](../crates/im-gui/src/views/shell_keys.rs),
  [`windows.rs`](../crates/im-gui/src/views/windows.rs): the window
  content, the main window, its keys, the secondary windows.
- [`views/onboarding.rs`](../crates/im-gui/src/views/onboarding.rs): draws
  the first start and unlock.
- [`views/backup.rs`](../crates/im-gui/src/views/backup.rs),
  [`model/backup.rs`](../crates/im-gui/src/model/backup.rs): the part
  "Backup" of Settings, the bar above the chats, the sheet with the words
  of a recovery key
- [`views/comeback.rs`](../crates/im-gui/src/views/comeback.rs): the return
  after a restore: the guide, the status line, the form of the old words,
  the question before a loss
- [`views/appearance.rs`](../crates/im-gui/src/views/appearance.rs):
  the iOS app and chat color choices.
- [`views/sidebar.rs`](../crates/im-gui/src/views/sidebar.rs),
  [`feed.rs`](../crates/im-gui/src/views/feed.rs),
  [`header.rs`](../crates/im-gui/src/views/header.rs),
  [`composer.rs`](../crates/im-gui/src/views/composer.rs),
  [`search.rs`](../crates/im-gui/src/views/search.rs): the chat list, the
  feed, the header, the composer, the search bar.
- [`views/info.rs`](../crates/im-gui/src/views/info.rs),
  [`group_info.rs`](../crates/im-gui/src/views/group_info.rs),
  [`verify.rs`](../crates/im-gui/src/views/verify.rs): the Info panel, its
  group part, the verification sheet.
- [`views/limited.rs`](../crates/im-gui/src/views/limited.rs): text fields
  with a limit, and the cut of a paste.
- [`views/new_chat.rs`](../crates/im-gui/src/views/new_chat.rs): the "+
  New" menu, the contact code and its QR code.
- [`views/new_chat/servers.rs`](../crates/im-gui/src/views/new_chat/servers.rs):
  operation-local server picker and view-bound group creation outcome.
- [`views/devices.rs`](../crates/im-gui/src/views/devices.rs): the Devices
  window, the code warning switch, and the Tor section.
- [`views/tor.rs`](../crates/im-gui/src/views/tor.rs): the Tor section: its
  state and the bridges, in Devices.
- [native header binding](../crates/im-gui/src/views/header_menu.rs):
  stable source tokens, bounds, permissions, and header action routing.
- [`views/chat_menu.rs`](../crates/im-gui/src/views/chat_menu.rs),
  [`toast.rs`](../crates/im-gui/src/views/toast.rs),
  [`about.rs`](../crates/im-gui/src/views/about.rs),
  [`theme.rs`](../crates/im-gui/src/views/theme.rs): the chat menu, the
  toasts, the About window, sizes and colors.

## tests

- `crates/*/tests/`: integration tests of each crate.
- [`crates/im-evidence/tests/`](../crates/im-evidence/tests/): tests across
  crates, with a real server and real clients.
- [`scripts/prove_first_chat.py`](../scripts/prove_first_chat.py): the
  terminal proof in PTYs.
- [`scripts/check-md.sh`](../scripts/check-md.sh): checks the line breaks
  of rumdl and the links of each markdown document; `--fix` formats.
- [`scripts/check-md-links.py`](../scripts/check-md-links.py): checks the
  relative links and heading anchors of each markdown document.
- [`scripts/hooks/pre-commit`](../scripts/hooks/pre-commit): stops a commit
  that adds a secret (gitleaks).
- [`.github/workflows/`](../.github/workflows/ci.yml): the checks on GitHub
  Actions; [`deny.toml`](../deny.toml) for `cargo deny`.
- [`scripts/build-pt.sh`](../scripts/build-pt.sh): builds the bridge
  programs `lyrebird` and `snowflake-client` at pinned versions.
- [`deploy/tor/`](../deploy/tor/compose.yaml): `tnomd` as a Tor onion
  service in Docker.
- [`tests/linux/Dockerfile`](../tests/linux/Dockerfile): the Linux build
  check.
- [`tools/gui-stand/`](../tools/gui-stand/README.md): the GUI check with
  live data.
- [Makefile](../Makefile): separate iPhone build/sign/install commands.
- [iPhone installer](../apps/ios/install.sh): private target selection,
  signing preparation, and verified install-only operation without launch.
- [installer tests](../apps/ios/tests/test_install.py): local target and
  command-boundary checks without a device.
- [iOS Rust bridge][ios-bridge]: presents the shared GUI and turns
  UIKit lifecycle and gesture callbacks into session and view actions.
- [iOS Settings](../apps/ios/native/Settings.m) and
  [interface](../apps/ios/native/Settings.h): grouped native navigation,
  stable controller updates, separate server list/details, key-bound
  Reconnect, Tor bridge child page, inline names, window theme,
  source-aware Back navigation, and lock dismissal.
- [Backup page](../apps/ios/native/Backup.m) and
  [interface](../apps/ios/native/Backup.h): the words of a recovery key,
  their check, the words of a lost primary, the question before a loss, the
  guide of a restore, the share sheet
- [Settings Devices](../apps/ios/native/SettingsDevices.m) and
  [interface](../apps/ios/native/SettingsDevices.h): device identity,
  password/biometric forms, expiring QR, SAS, history, and transfers.
- [Settings ABI](../apps/ios/rust/src/settings.rs): borrows the existing
  session and gates inactive, locked, or stale native sources.
- [Settings contract tests](../apps/ios/tests/settings/SettingsContractTests.m)
  and [UI tests](../apps/ios/tests/settings/SettingsUITests.m): native
  navigation, lock during a push, and passive notification consent.
  [runner](../apps/ios/test-settings.sh).
- [server contract tests](../apps/ios/tests/settings/ServersContractTests.m)
  and [server UI tests](../apps/ios/tests/settings/ServersUITests.m): list
  layout, detail isolation, stable keys, name editing, and navigation.
- [actual-host Settings checks](../apps/ios/tests/settings/SettingsActualHostTests.m)
  and [runner](../apps/ios/test-settings-host.sh): separate disposable app
  container, draft retention, incoming bytes, and reconnect recovery.
- [iOS platform adapter][ios-platform]: implements shared clipboard
  and Keychain calls through the native host.
- [iOS view helpers][ios-mobile]: enable phone policy in the shared GUI.
- [iOS layout model][ios-layout]: calculates safe-area, keyboard, and
  landscape geometry for the phone views.
- [iOS Tor adapter](../apps/ios/native/Tor.m) and
  [ABI](../apps/ios/native/Tor.h): in-process IPtProxy listeners and
  generation-bound stop; [fixture](../apps/ios/tests/tor/TorTests.m) and
  [runner](../apps/ios/test-tor.sh): profile-free native transport checks.
- [iOS native composer](../apps/ios/native/Composer.m) and
  [header](../apps/ios/native/Composer.h): visible text view and editing
  lifecycle; [Rust ABI](../apps/ios/rust/src/composer.rs) connects edits
  and snapshots to the current composer.
- [composer tests](../apps/ios/tests/composer/ComposerTests.m) and
  [UI tests](../apps/ios/tests/composer/ComposerUITests.swift):
  profile-free native editing, composition, undo, layout, typing, and menu
  checks.
- [participant session](../crates/im-gui/src/views/root/participant.rs):
  binds native navigation to a chat/member, validates actions, exports
  current state, and restores the source focus and keyboard.
- [direct Info subject](../crates/im-gui/src/views/root/participant/direct.rs):
  native direct-chat metadata, waiting/ready verification, existing rename,
  access, local appearance, and delete commands.
- [native creation subject](../crates/im-gui/src/views/root/participant/creation.rs):
  token/view-bound group creation, alias actions, and invitation output.
- [native personal invitation](../crates/im-gui/src/views/root/participant/invitation.rs):
  view/token-bound personal code output and pinned server validation.
- [limit of a native field](../apps/ios/native/LimitedField.h): stops keys
  and cuts a paste at the limit.
- [native Invite someone](../apps/ios/native/InviteSomeone.m) and
  [interface](../apps/ios/native/InviteSomeone.h): full-screen invitation
  form, server choice, retained fields, kind, and QR/Copy/Share navigation.
- [native group creation](../apps/ios/native/GroupCreation.m) and
  [interface](../apps/ios/native/GroupCreation.h): UIKit creation, server
  choice, fixed server identity, keyboard-aware alias fields, and compact
  invitation sharing.
- [group Info subject](../crates/im-gui/src/views/root/participant/group.rs):
  group metadata, paged row binding, member child selection, and existing
  permission-checked commands.
- [native group pages](../apps/ios/native/GroupInfo.m) and
  [header](../apps/ios/native/GroupInfo.h): group lists, native names/link
  fields, invitations/QR, requests, rights switches, and confirmations.
- [UIKit participant flow](../apps/ios/native/Participant.m) and
  [header](../apps/ios/native/Participant.h): grouped profile, alias, role,
  verification, native confirmations, push, and swipe-back navigation.
  [Rust ABI](../apps/ios/rust/src/participant.rs) passes bounded snapshots
  and token-bound actions.
  [UI fixture](../apps/ios/tests/participant/main.m) and
  [tests](../apps/ios/tests/participant/ParticipantUITests.m) exercise
  native controls without a real profile or service; run them with
  [the fixture script](../apps/ios/test-participant.sh).
- [native member targets](../crates/im-gui/src/views/member_menu.rs):
  binds participant-menu identity, permission/access state, action codes,
  and source bounds for feed and Info entry points.
- [iOS message menu](../apps/ios/native/MessageMenu.m) and
  [header](../apps/ios/native/MessageMenu.h): native context interaction,
  message, chat-row, and participant previews, bounded C ABI, primary
  context controls, actions, and cleanup.
- [iOS header menus](../apps/ios/native/HeaderMenus.m) and
  [interface](../apps/ios/native/HeaderMenus.h): visible circular native
  system buttons, standard UIKit menus and press behavior, native chat-list
  search, shared-theme colors, keyboard activation, source invalidation,
  and cleanup.
  [contract tests](../apps/ios/tests/message-menu/HeaderMenusTests.m) check
  visibility and permitted menu items.
- [iOS message-menu host](../apps/ios/tests/message-menu/main.m),
  [contract tests](../apps/ios/tests/message-menu/MessageMenuTests.m), and
  [UI tests](../apps/ios/tests/message-menu/MessageMenuUITests.swift):
  profile-free native menu and real long-press checks.
- [iOS UIKit host][ios-native]: embeds GPUI and handles window,
  lifecycle, and native text input.
- [iOS launch runner](../apps/ios/test-launch.py): cold launches and
  foreground return without resetting the simulator profile.
- [iOS first-frame check](../apps/ios/tests/FirstFrame.swift): tests for
  nonblank rendered app content outside the system bars.
- [iOS background controller](../apps/ios/native/Background.m): opt-in,
  local alerts, bounded background runtime, and retained-screen
  authentication.
- [iOS background native tests](../apps/ios/tests/background/BackgroundTests.m):
  controlled OS replies with the production controller, in an isolated
  [host](../apps/ios/tests/background/main.m), through the
  [runner](../apps/ios/test-background.sh).
- [retired iOS input probe][ios-probe]: history note only; current input
  checks use the keyboard, composer, and handoff hosts below.
- [iOS input handoff](../apps/ios/input_handoff.rs): Objective-C reference
  ownership and window backpointers, shared by the backend and host tests.
- [iOS shadow document](../apps/ios/native_document.rs): synchronizes the
  focused GPUI field with UIKit context and forwards native replacement and
  composition edits.
- [iOS text edit ranges](../apps/ios/text_edit.rs): calculates minimal
  replacements and native selection/IME reconciliation in UTF-16 units,
  with standalone boundary regressions.
- [iOS floating cursor](../apps/ios/floating_cursor.rs): routes the
  software keyboard trackpad gesture to the focused GPUI input.
- [iOS keyboard Rust fixture](../apps/ios/tests/keyboard/src/lib.rs): one
  local Textarea with the production prepared backend and value feedback.
- [iOS keyboard UIKit host](../apps/ios/tests/keyboard/main.m): native
  reference input, GPUI value labels, and deterministic input actions.
- [iOS keyboard UI tests](../apps/ios/tests/keyboard/KeyboardTests.swift):
  software-key replacement, caret ordering, and native composition;
  [runner](../apps/ios/test-keyboard.sh) builds the isolated simulator app.
- [iOS native input tests](../apps/ios/tests/): a UIKit host for the
  production adapter and UI tests of password-to-text transitions.
  [runner](../apps/ios/test-input.sh) builds this host on a simulator.

[return-hooks]: ../crates/im-core/src/client/bring_back/hooks.rs
[ios-bridge]: ../apps/ios/rust/src/lib.rs
[ios-platform]: ../apps/ios/rust/src/platform.rs
[ios-mobile]: ../crates/im-gui/src/mobile.rs
[ios-layout]: ../crates/im-gui/src/model/mobile.rs
[ios-native]: ../apps/ios/native/
[ios-probe]: ../tools/ios-input-spike/README.md

## documents

- [bug report template](../.github/ISSUE_TEMPLATE/bug_report.md): GitHub
  bug intake; GitHub Issues holds reports and acceptance.

- [publication](publication.md): source export and private audit
  boundaries.
- [licensing](licensing.md): MIT, dependency inventory, and distribution
  gates.
- [testing](../TESTING.md): the kinds of tests, how to run them, coverage.
- [README](../README.md): for people: status, build, usage. not a task
  guide.
- [feature map](features.md): features, their rules, code, and tests.
- [protocol](protocol.md), [storage](storage.md),
  [threat model](threat-model.md), [standards](standards.md): the reference
  documents.
- [backlog](backlog.md): features and technical follow-ups with no plan.
  [GitHub Issues](https://github.com/crazybrake/tnom/issues): bugs.
  [former defect headings](../BUGS.md): migration links, not bug status.
- [plans and designs](superpowers/README.md): the stages, their state, the
  next step. `specs/` and `plans/` hold the designs and plans by date.
- [`docs/adr/`](adr/): decision records.
- [`docs/evidence/`](evidence/): evidence of the first stages. `runs/` is
  generated.
- [`docs/ideas/`](ideas/): ideas with no decision.
- [handoff](handoff.md): the project before the code. not the current
  state.

## stored samples

- `samples/<version>/`: data of each release (a server vault, profiles, the
  request frames) that `crates/im-evidence/tests/samples.rs` opens with
  each build ([release.md](release.md), "release steps").
- `samples/archive-1.tnombackup`: a backup file of version 1 with a key for
  tests; each later client must read it.
- `samples/archive-1-keys.tnombackup`: the same with the sealed copy of the
  keys; each later client must open it and wait for its chats. the keys are
  of a test server that is gone.

## links and references

- [project instructions](../AGENTS.md)
- [feature map](features.md)
- [backlog](backlog.md)
