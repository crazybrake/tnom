# backlog

## status

feature ideas, designs, and technical follow-ups that have no plan yet.
each task gets a spec and a plan before work starts. the order is not a
priority. [GitHub Issues](https://github.com/crazybrake/tnom/issues) is the
source of truth for bugs. migrated defect sections below retain links only;
do not maintain bug status here. mixed review notes retain planning
context.

read this file again and again, not only when a task is added: at the start
of each stage or plan, and before each merge to `master`. at each read,
remove the done items, and name to the owner each item that is a defect or
that the current work touches. an item that nobody reads is lost.


## legacy receivers retain a cleared group name

tracked in [GitHub issue #9](https://github.com/crazybrake/tnom/issues/9).
the issue records both old-client reports and owner verification with new
GUI and TUI receivers.

## native iOS group-name form exposes an internal placeholder

tracked in
[GitHub issue #58](https://github.com/crazybrake/tnom/issues/58). reports,
evidence, and acceptance are maintained in the issue.

## native iOS chat search retains unrelated rows

tracked in
[GitHub issue #59](https://github.com/crazybrake/tnom/issues/59). reports,
evidence, and acceptance are maintained in the issue.

## iOS native menu button restoration feels too strong

tracked in
[GitHub issue #60](https://github.com/crazybrake/tnom/issues/60). reports,
evidence, and acceptance are maintained in the issue.

## iOS review of 2026-12-16

owner requests from a 39-item iOS review. original item numbers are kept
for traceability. this is a record of future work, not an implementation
plan or a change to release scope. the reported defects (items 1, 3, 6, 8,
18, 20, 21, and 30) are recorded in the
[live review bug list](../BUGS.md#ios-live-review-of-2026-12-16).

- item 2: move Settings to native iOS controls. include the existing
  [desktop transfer labels](#desktop-and-terminal-transfer-destination-labels).
  this continues the [native UI direction](#native-ui-for-the-ios-client).
- item 4: use different colors for aliases and names so that a person can
  distinguish them. decide the exact locations and accessible colors.
- item 7: replace the entry window with Close/Unlock. design the desired
  entry and unlock presentation; the replacement was not specified.
- item 9: "edit". retain this request as supplied; the object to edit and
  the missing or incorrect behavior need clarification.
- item 10: server for Saved messages. clarify the intended server choice
  and behavior with several servers; no storage or routing decision yet.
- item 12: allow the message editor to expand to the full screen.
- item 13: help. define the desired help content and entry point.
- item 15: close search by scrolling. clarify whether scrolling dismisses
  the keyboard, the search interface, or both, and which gesture does it.
- item 16: search in chats. clarify the missing capability and whether this
  means one chat, all chats, or finding a chat in the list.
- item 17: backup and restore: the iPhone has the page Backup in Settings,
  the restore at the first start, and the return into the chats; the live
  check is open ([task](#a-backup-of-a-profile-and-its-restore)).
- item 19: text formatting. define supported formatting and editing,
  display, and cross-client behavior before choosing a stored format.
- item 22: remove manual shortcut handling in favor of standard platform
  behavior. identify the handlers and retain needed keyboard access.
- item 23: message selection mode with actions such as delete and copy.
  extend the existing
  [message-list editing task](#edit-the-message-list-in-the-gui) and
  [chat-menu entry point](#ios-chat-menu-opens-message-list-editing-and-chat-clearing).
  define which actions apply to mixed selections and deletion scope.
- item 24: use a native iOS text field for the search query. address the
  keyboard occlusion and composer issues in bug items 20 and 21.
- item 25: internationalization and localization. the owner wrote "i10n,
  l18n"; record the intent as i18n/l10n and define languages later.
- item 26: add image icons for chats.
- item 27: add chat themes; coordinate with the
  [existing theme task](#the-look-of-the-gui-as-a-theme).
- item 28: add disappearing messages. define expiry, offline devices,
  synchronization, and retained backups before implementation.
- item 29: add temporary chats that self-destruct after a set time. define
  what expires, who chooses the time, and effects on each device. keep this
  separate from the lifetime of individual messages in item 28.
- item 38: add fuzz testing. first choose targets, invariants, and a
  bounded run method; the request did not specify a component.
- item 39: study the Signal server and compare its ideas with tnom's
  design. record useful and unsuitable choices with reasons and explicit
  privacy and architecture tradeoffs. this is research, not an approved
  change of architecture or a request to copy code.

## locked memory of SQLCipher past `ulimit -l`

`cipher_memory_security` makes SQLCipher lock each of its allocations with
mlock. on Linux the lock stops at the limit `ulimit -l` (often 8 MB; the
Linux CI tests pass it, with about 28,000 failed locks in one run). past
the limit, the memory of the vault can go to swap. on macOS and iOS the
limit and the size of the locked memory are not measured.

the SQLCipher log is off, so the failure is now silent. open points:

- find the size of the locked memory of a real profile, and the limit on
  Linux desktops, macOS, and iOS.
- warn the person once (log and client) when the limit is low, for example
  from `getrlimit(RLIMIT_MEMLOCK)` at the start, with the advice to raise
  `ulimit -l` or to use encrypted swap.
- decide if a low limit must stop the client, or only warn.
- state the result in the threat model (i2).

## a profile lock held by a child process of a parallel test

tracked in
[GitHub issue #61](https://github.com/crazybrake/tnom/issues/61). reports,
evidence, and acceptance are maintained in the issue.

## gateways and invitation onboarding

the [gateway design][gateways] records the owner discussion of 2026-11-13:
full access by invitation, independent gateways in one client, a
server-enforced limit of 1000 chats per user per gateway, temporary contact
from groups, and trust boundaries. recovery proposals and unresolved access
and quota mechanisms are marked separately.

this is future work, not implemented behavior or an execution plan. the
full-access decision supersedes the earlier join-only proposal. a later
server code must not be required to create chats. a profile that starts
from an invitation alone is part of this work: the inviter makes the logs
of the joiner, as the device link does. the anonymous-token idea below
remains a candidate; its registration and quota policy must follow the new
design.

[gateways]: superpowers/specs/2026-11-13-gateways-design.md

## reply to a message

the owner asked on 2026-11-09 for a reply: a message that names an earlier
message and shows a short quote of it. the reference goes inside the
encrypted text, so it is a protocol change; it needs a spec for the record
format, a deleted or unknown target, and both clients.

the owner decided on 2026-11-14 to put the reply into stage E of the
gateways work, and on 2026-11-21 took it out of stage E: it waits for a
later stage, so that stage E only closes the access work. the code has no
reply record yet, so the stage of the reply first adds the record format to
`im-core`.

- GUI: the reply action and the quote in the message list.
- terminal client: it shows the quote as one cut line above the text of the
  reply (`┃ alice: the start of the text…`), because a reply from a GUI
  peer has no sense with no quote.
- terminal client, send: the design that the owner accepted is the
  selection mode that deletion uses, the key `r`, and one grey line with
  the quote above the input; Enter sends, Esc removes the quote. it is a
  separate small task after the display. a jump to the first message is not
  in the first version.

## rights for one member

the owner asked on 2026-11-09 for rights that an admin gives to one member:
invite and approve join requests. today the admin rights are one set for
the role, and only an owner or admin approves a link request. it changes
the group state format and the commit rules, so it needs its own spec after
the group admission plan.

## anonymous direct contact from a group

### problem of contact

groups are anonymous: a member knows the others only by a local name. a
member who wants to talk to another member alone has no way to do it
without a contact code from outside, which shows who the person is.

### idea for contact

a member sends a contact request to another member inside the group, sealed
to that member. the receiver accepts or ignores it. on accept, a new direct
chat starts with new keys, so that the direct chat does not link to the
group identity on the server. the owner asked for this on 2026-11-08.

### open points for contact

- spam: a limit of requests, and a group right to send them.
- whether the direct chat shows that it came from a group.

## more devices for one account

design: `docs/superpowers/specs/2026-11-10-multi-device-design.md`.

### problem of one device

each profile is one device with its own MLS keys. a person cannot use one
account on a Mac and a phone, and settings cannot show the active sessions
of an account.

### idea for devices

- each device is its own leaf in each MLS group of the account.
- a new device joins with a QR code from a device that the account has.
- a device list in settings, with "remove device", which removes the leaf
  from each group.

### open points for devices

- how the members of a group see that two leaves are one person.
- how the verification code covers more devices.
- how a new device gets the history: an old device sends it, see the spec,
  section 8.
- the change to the protocol and the threat model.

## a failed first link

found on 2026-11-14 on the iPhone by the session of the iOS client; the
defect is in the shared Rust code.

- fixed in task 4a of gateways stage B: `Client::connection` returns none
  for the state of a failed first link. the branch `feat/ios-client` has
  the same rule on the old form of the state; the two must meet at the
  merge (same test names).
- open: the cause of the failed first `PostJoin` on the phone is not known
  (same Wi-Fi, local network access allowed).
- open: the worker drops the real link error (`UnlockFailure::Other`), so
  the screen always says "use a new link code". the branch
  `feat/ios-client` adds safe error categories in `im-app` and `im-gui`.
- fixed in task 13 of gateways stage C: `failure_of` maps `RedeemProblem`
  to `UnlockFailure::Code`, so the own text of a refused voucher or right
  reaches the first-start form. open (stage E): merge with the
  startup-error categories of `feat/ios-client`.

## first start by a code follow-ups

found in task 6 of gateways stage C.

- open: a direct contact code saves its chat only after the join post gets
  its number. a lost reply of that first post leaves no chat and no
  attempt, and the post may be in the box: the next try with the same code
  posts a new request. a group join saves the attempt first and does not
  have this gap. the direct join could save its attempt before the post, as
  the group join does.
- open: `Problem::NoAccess` (library, text of the no-access rule) and
  `AccessProblem::NoAccess` are two types for one case; `halts` reads the
  first one. merge them when a screen needs the typed value.
- open: `Start::begin` drops the `ChatId` that `initialize_from_code`
  returns, so the client does not open the joined chat first.

## gateways stage A follow-ups

from the final review of gateways stage A.

- statistics: count quota refusals by kind and show the share of the
  ceiling.
- the TLS tests assert any error, not the `ProtocolVersion` alert.
- stage B: add a test of the refusal of an identity key.

## devices stage 2 follow-ups

from the final review of stage 2. raise the priority of the first item for
the stage of device removal.

- the sender index of a past epoch: a leaf index of an old epoch can point
  at another device after a removal. needs a check before the removal
  stage.
- the ghost device on D1 when D2 retries after D1 confirmed. tie to the
  device removal stage.
- `sync_self` skips the trailing `flush()` after an error
  (`sync.rs:229,270`). log a non-network `sync_self` error with
  `tracing::warn`; do not put it in `first`.
- D2 shows the SAS about a day after a reject or an expiry
  (`devices.rs:150,504`).
- a lost Leaf or Package, or a failed `join_device`: the transfer stops
  with no re-send, and D1 marks it Done. `commit_add` maps non-db errors to
  `Ok(false)`, so the transfer is dropped for good (`transfer.rs:526,608`).
- own text from another device has no `record_token`, so this device cannot
  erase its server copy.
- a direct chat shows no peer device count (`MemberView` only for groups).
- both owner devices run the departed-manager rotation: one wasted request,
  it converges, untested (`group.rs:903,1404`).
- a device add holds the pending-commit slot: a user group change gets Busy
  with no reason.
- demotion is not checked at the Offered step (tokens are dead after the
  rotation, no leak).
- a pre-upgrade `Access{to: root}` outbox entry is dropped if the root leaf
  went before the flush (`client/group.rs:1070`); `queue_access` skips a
  role holder with no leaf, untested (`client/group.rs:1041`).
- `join_self` compares leaf-key sets; add member count == list length
  (`self_group.rs:414`). `load_psks` and build storage errors map to
  invalid (`self_group.rs:357`). no tests for primary change, Remove or
  Update proposal, path leaf change (`self_group.rs:470,474,492`).
  `to_extension` does not validate; add a comment (`self_state.rs:917`).
- `await_link_welcome`: a fetch error skips the `WELCOME_WAIT` cleanup
  (`devices.rs:443`).
- the `LinkReply` AEAD has no AAD and the header has no version
  (`link_code.rs:201-245`). `decode` allows 300 s skew past the 10 min life
  (`link_code.rs:86,167`). error text "invalid code" against "invalid link
  code" (`link_code.rs:137`). `FIXED_SAS` sits after its use
  (`link_code.rs:362`).
- a forged Welcome has a junk payload; only the forged Offer proves the
  primary check. the welcome payload chain hash is unused and the comment
  disagrees (`transfer.rs:377,428`). the test helper `offer()` builds a
  Link (`transfer.rs:742`). the D2 chat is Unverified (stage 3b).
- a direct append failure skips `read_log` in that sync (`sync.rs:850`).
  `start_update` hides non-SQLite errors with no log line (`sync.rs:917`).
  `own_leaf_ready` loads the MLS group at each sync (`sync.rs:908`).
- the sender leaf goes through `root_of` twice for a commit (`mod.rs:436`,
  `group.rs:411`). Capabilities are compared by `==`, which depends on
  order (`mod.rs:410,441`). the lost-commit evidence test does not assert
  the loss (`caps.rs:1042`). `device_chat` builds `GroupState` twice
  (`client/group.rs:1499`).
- no tests for own Left ignored, own Caps skip, removal line and count
  down, `MemberView.devices` through `Client`. the comment of
  `device_counts` has a poor wording.
- `/device` subcommands are case-sensitive but `device_join_rest` is not.
  the `LinkSas` and `LinkCode` event payloads are unused. the worker
  mapping of `LinkDevice`, `JoinDevice`, `ConfirmLink` is untested. an
  unreachable `None` arm in `parse_device_join`. the comment of
  `Event::Imported` sits above the new arm (`state.rs:617`).
- the GUI Devices window: `sync` runs from `render()` and changes fields
  (`devices.rs:355,383`), an unused `TransferView` line (797), an unused
  `clock` field, an expiry seen only on the 15 s tick, tests check presence
  and not the SAS text, a tempdir leak in tests, the empty-feed button
  takes two steps. `panels.rs:513` calls `now()` with no link.
- `LinkJoin.join_box` is required under `deny_unknown_fields`: fine while
  stage 2 is unshipped.
- the tolerant reader of `own.offer` and `own.joining` drops any value that
  does not parse, not only the old shape (`state.rs:93-101`); no round-trip
  test of a current `LinkJoin`. the reply HPKE uses ChaCha20-Poly1305, the
  MLS suite uses AES-128-GCM (documented). `reply_key` is not checked when
  the request comes.
- `link_device`: a join box stays if `create_log` fails after it; the reply
  logs of expired or rejected offers are never closed. a failed
  `initialize_from_link` leaves one unused identity leaf. no notice "this
  device is not linked" after the wait ends, only on an action.
- a transfer that starts has an empty `late` list, so a group shows its
  title until the first step; the "and N more" text is untested.
- `tnomd`: a read-only open of a profile that needs WAL recovery after a
  crash fails with the general text; start the server once to recover.
- the first device is named "device 1"; there is no rename of a device.
- the GUI `build.rs` repeats the commit logic of `im-cli`.

## devices stage 3a follow-ups

from the final review of stage 3a. the first item must be done before a
release beyond the devices of the owner.

- version skew: a client of stage 1 or 2 of another person that sent
  `devices-v1` refuses a sibling Remove and a rekey, and this splits the
  group. gate both on a new caps marker (for example `devices-v2`).
- task 1: `drop_refused_add` has no `tracing::warn`; test clutter.
- task 2: `advance_transfers` loads and saves `State` on each sync of a
  primary that has other devices.
- task 4: no test of the `open_devices` output; no test of the refusal with
  devices off; a KeyChange of a bound leaf maps to `invalid()`; the doc of
  `rekey_leaf` omits `devices_on`; a plain string error.
- task 5: `known_caps` counts readers; the Committing step loop is copied 3
  times; no test of the welcomed-maker arrival match; an orphan signer
  stays when `key_package` fails in `rooted_offer`; RootSent stays forever
  when the primary skips a root (`MAX_CHATS`, peerless chat, reader). it
  needs a visible state.
- task 6: `commit_rekey` maps non-rusqlite errors to wait with no log; an
  unused signer stays after a lost rekey; the root stays when the maker
  became a reader or the chat closed.
- task 7: a reader's departing chat waits forever; a group with one person
  gets no proposals; `delete_and_tell` drops the `flush_self` error (log
  it); `unwrap_or(false)` in the filter; a partial append in leave is
  untested.
- a failed user action resumes any open terminal form: it must resume only
  a working form when no action is pending, else it clears typed text or
  allows a second submit (`app.rs` `sync`).
- a rotated waiting commit with no `seq` is dropped at `left`, and the new
  write token never reaches the others (as before stage 3a).

## iOS legacy screens overlap at the largest accessibility text size

tracked in
[GitHub issue #62](https://github.com/crazybrake/tnom/issues/62). reports,
evidence, and acceptance are maintained in the issue.

## iOS keyboard and modal findings

owner reports from 2026-11-14; work stopped at the owner's request. record
these findings without treating a proposed change as a fix:

- ordinary text entry always offers password selection with a key icon.
  inspect native secure-input state and autofill classification later.
- each software-keyboard press appears to redraw or flicker. this is an
  owner observation; it has not been measured or independently reproduced.
- opening a participant through More, then tapping outside the input,
  crashes on iPhone. the report confirms main-thread stack exhaustion in
  GPUI layout. an optimized development build is pending verification.
- Face ID opt-in for an existing profile has source changes and two passing
  model tests, but no installed or verified phone update yet.
- camera QR linking remains deferred; manual linking now works on the
  owner's iPhone, including chat arrival after primary confirmation.

update from owner checks on 2026-11-21, source `5b41762`: an initial
message-input check showed no key icon or flicker; its chat type was not
recorded. a later group-chat check shows a password entry suggestion and
keyboard flicker while typing. after re-entering the app and unlocking
through Face ID, the owner reports no key icon or flicker, but tapping the
chat area still does not hide the keyboard. the keyboard also flickers in
the new-group form; a shared cause is not established. the participant
sheet did not crash in the owner's check, but its layout needs review. a
later update added the feed dismissal request; the owner confirmed that
tapping the chat area hides the keyboard and that repeat Face ID unlock
works. after password unlock in the updated app, the owner saw neither the
key icon nor keyboard flicker in the group composer and the new-group form.
the [password input plan][ios-password-plan] records those live results.
the participant sheet layout remains in [defects](../BUGS.md).

[ios-password-plan]: superpowers/plans/2026-11-21-ios-password-input.md

owner conclusion from the experiments of 2026-11-14: the defects are the
interface (it does not look like iOS), a wrong focus, no cursor movement in
the text as in a normal input field, and no autocorrection. the owner asks
whether the iOS client should use the native kit (UIKit or SwiftUI) over
the shared Rust core. this is an open decision, not a change of plan. on
2026-11-21 the owner chose to fix the working GPUI client and rejected a
toolkit migration for this work. keep the input fixes within that client.
the historical discussion is also in the main backlog on `feat/gateways-b`,
section "native UI for the iOS client".

see the [iOS handover](ios-handoff-2026-11-14.md) for exact source state,
checks, evidence, signing, safety constraints, and next-session guidance.

## iOS chat menu opens message-list editing and chat clearing

owner request on 2026-12-06: the chat's ellipsis menu should also open a
mode for editing the message list, including an action to clear the chat.
provide this entry point in addition to message actions reached by a long
press.

open design point: what Clear chat removes, and whether its effect is only
local or also applies to other participants. the owner has not selected
these semantics. status: backlog only; do not implement it as part of the
swipe-mask fix.

## native iOS input test loses keyboard focus

tracked in
[GitHub issue #63](https://github.com/crazybrake/tnom/issues/63). reports,
evidence, and acceptance are maintained in the issue.

## iOS menu fixture does not rotate during the landscape check

tracked in
[GitHub issue #64](https://github.com/crazybrake/tnom/issues/64). reports,
evidence, and acceptance are maintained in the issue.

## iOS lock by shaking the phone

owner request on 2026-12-11: shaking the iPhone locks the app screen. use
the existing profile lock lifecycle so that chat contents, native pages,
and the keyboard are covered immediately and pending writes retain the
existing close behavior. this records a future task, not an active
implementation.

before implementation, define shake recognition, accidental-trigger
handling, whether it needs its own switch, and the behavior while a native
form or a biometric prompt is open.

## iOS decoy profile

owner request from 2026-11-28, clarified on 2026-12-11: an optional
parallel test/decoy profile in the iOS app. the option is off by default.
when enabled, every app opening shows the decoy profile first and does not
immediately request authentication for the primary profile.

a pinch gesture in either direction opens the primary-profile
authentication flow. only then request biometrics or the primary password;
the gesture itself does not unlock the primary profile. keep the ordinary
opening flow when this option is off. this is a backlog item, not an
implementation request for the current Tor stage.

before implementation, define creation and separate encrypted storage of
the decoy, return from the primary profile, background and notification
behavior, failed authentication, and an accessible alternative to the pinch
gesture. the decoy must not expose the primary chat list or retained native
pages. resolve these details in its design.

## iOS push notifications

test infrastructure finding on 2026-12-05: the existing
[iOS peer stand](../tools/gui-stand/demo/src/ios.rs) and
[demo entry point](../tools/gui-stand/demo/src/main.rs) do not compile
against the current Action API. Contact now needs NewDirect and Join needs
a note argument. update the helpers and verify the documented stand
command. the notification investigation uses an adapted disposable copy,
not a claim that the checked-in helper works.

local background follow-up, source inspection on 2026-12-05: the
[controller](../apps/ios/native/Background.m) ignores task-registration and
submission failures and local notification submission errors. expose a
coarse local status so a refused background request can be distinguished
from an accepted request that iOS has not run yet. do not log message data,
chat IDs, delivery routing, or secrets. this is separate from removal of
the app-imposed scheduling delay.

owner decision on 2026-11-30: use a separate notification relay with a
different public IP, between the message server and Apple APNs. only the
relay connects to APNs. the message server must not connect directly,
including on failure or retry; deployment egress rules must enforce this.
Apple must not receive the message server's address, hostname, endpoint, or
links in the push request.

notifications are independent of message sync and off by default. while
off, do not request notification permission, register for remote push,
register a delivery token, or start notification network work. a push
carries only a generic "New messages" alert and required APNs routing and
authentication fields. no message content, sender, chat, or message IDs go
to APNs. the relay must not receive message content or chat-read secrets.

before opt-in, explain that Apple still sees the relay IP, the delivery
token, app/provider identity, and timing. the relay sees delivery routing,
timing, and the source address of a direct message-server connection. this
hides the message server address from direct APNs requests; it does not
prevent traffic correlation or give metadata-free push.

status: the relay architecture is selected; APNs implementation and
deployment remain pending. the first implemented option is
[local background checks](ios.md#background-notifications), approved on
2026-12-05. it retains the open profile in memory, uses system-granted
runtime, and sends no APNs requests. it does not replace timely remote
delivery. there is no APNs provider or push entitlement. the current
notification setting controls local background checks only. prerequisites
are Apple Developer Program membership, push capability and signing,
provider credentials, and a relay deployment. the owner can run the relay;
no third-party notification subscription is required.

remaining design: authenticated relay routing, token registration and
rotation, storage and log retention, rate limits, revocation, and offline
disablement cleanup. disablement stops new work and retries; account for
pushes already accepted outside the app. sync must work when the relay is
down. no local-only alert is a substitute for background remote delivery.

see [the planned iOS boundary](ios.md#planned-push-notification-boundary)
and
[the disclosure threat](threat-model.md#i4-planned-push-relay-metadata).
the local background option provides best-effort checks only while the
process retains an open profile. termination requires another normal
unlock. no timely delivery while suspended or terminated is promised.

## slow tests

done in part on 2026-11-14: `Cargo.toml` gives `argon2`, `blake2`, and
`libsqlite3-sys` the optimization level 3 in dev builds. the device tests
of `im-evidence` went from 112 s to 12 s. open: the MLS and other crypto
crates are still not optimized in dev builds; measure a full workspace run
before a change there.

found on 2026-11-15: a new test binary waits 1.5 to 2 minutes at its first
start while `syspolicyd` and `XprotectService` are busy (the process stands
at `_dyld_start` with no CPU use). this looks like the macOS check of new
programs; it is not proven. a full run with many new test binaries takes
much longer for this reason. the owner can put the terminal into "Developer
Tools" (Privacy & Security); that is the owner's choice, and it lowers a
protection.

## native UI for the iOS client

owner decision confirmed on 2026-12-18: replace the iOS GPUI interface with
native UIKit screens over the shared Rust core. migration is now the chosen
direction, starting with Settings, then the chat list and chat screen. the
native header controls were accepted on 2026-12-18. the
[migration design](superpowers/specs/2026-12-18-ios-native-interface.md)
defines stages and preservation requirements; no whole-client rewrite is
claimed complete.

the
[Settings implementation plan](superpowers/plans/2026-12-20-ios-native-settings.md)
was prepared on 2026-12-20. it covers the session adapter, native Settings
and its children, request ownership, and actual-host verification. the
owner approved inline execution on 2026-12-20. the session adapter, native
navigation, Appearance, and Connection are implemented. device controls and
final acceptance remain.

the owner tried the iOS client with the GUI toolkit on 2026-11-14 and found
that the input does not behave as a native field:

- the interface does not look like iOS.
- the focus is wrong.
- the cursor does not move in the text as in a normal input field.
- there is no autocorrection.

before implementation, define the migration stages, the boundary between
UIKit and the shared Rust code, and the tests for behavior and existing
profiles. decide which parts of `im-app` the native interface needs and how
the binding exposes them. account for the separate maintenance of the iOS,
desktop, and terminal interfaces.

status: the message composer is the first bounded UIKit step under
[the approved design](superpowers/specs/2026-12-08-ios-native-composer-design.md).
the owner gave a positive phone check of native message input on
2026-12-08. the owner approved the native participant screen on 2026-12-10,
including alias, verification, roles, and swipe navigation:
[design](superpowers/specs/2026-12-10-ios-participant-design.md).
the owner accepted that bounded step on iPhone. the owner accepted
[direct-chat Info](superpowers/plans/2026-12-11-ios-direct-info.md) on
2026-12-11. [group Info](superpowers/plans/2026-12-11-ios-group-info.md)
was also accepted on iPhone. the remaining migration follows the staged
order above; calendar dates and completion marks are not assigned.

## remove this device and sign out

request of 2026-12-02 and 2026-12-03: also let a person remove another
linked device from the Devices screen, including on iOS. the core and the
GUI have no removal action yet. most of it exists
([model](model.md)):

- the rules already let a device remove a leaf of the same person, with no
  right (`devices` in `rules.rs`); the removed device takes no part, so a
  device that never comes online again goes the same way.
- `remove_member` already commits a removal and rotates the tokens that a
  person loses; `leave` already proposes the removal of each own leaf.

new work: a `Plan` that removes one leaf (today `Plan::removes` takes a
person with all its leaves); that commit in each chat of the person and in
the self group; a rotation of write and manage when a device goes (the
devices of a person share them); and a handover of the primary role when
the primary goes. a removal cannot take back data already on the removed
device.

the owner asked on 2026-11-12 for an action "remove this device" (sign out
of this device). before the profile data goes, the device removes its leaf
from the self group and from each chat, so no dead leaf stays and the slot
of 5 devices is free. a primary hands the primary role to another device
first, or the action warns that no device can link a new one. today a
deleted profile leaves its leaves in all chats, and a deleted primary
leaves the other devices with no primary. it belongs to stage 4 (removal
and recovery) of the devices spec.

## command-line tool for chats and invitations

the owner asked on 2026-11-15 for a command-line tool that works with chats
and invitations with no GUI and no terminal view (`im-tui`). today each
action goes through a screen. the tool must do the main actions as commands
that a script can run: list the chats, send and read messages, make and
open contact codes and group codes, make and accept access invitations
(gateways stage C), and redeem a voucher. the output must be easy to parse.
it helps to test the stages part by part and to drive a live check from a
script.

owner decisions of 2026-11-15: both modes, one command for each start and a
running process with a socket; the output format comes from a flag (text
for a person, JSON for a script).

the vault password (owner approved on 2026-11-15): the running process is
the agent, as `ssh-agent`: it opens the vault once and keeps it open; a
one-shot command goes through its socket (mode 0600, in the data folder)
and needs no password. with no agent, a one-shot command asks on the
terminal, or reads the password from a file descriptor (`--password-fd N`,
as `gpg --passphrase-fd`). an environment variable is for tests only: other
programs of the same user can read it (`ps eww`), and child processes get
it. also: while the agent runs, one-shot commands must not open the vault
themselves, because two processes would write one store.

## protocol rules for the release

from part 0 of gateways stage C (2026-11-15): version 4 has `hello`, named
features, and the code `upgrade`. before the release to other people:
choose how long a server takes the version before the current one (N
months), and keep example frames, records, and codes of each released
version in the repo, with tests that the new build reads them.

## a flood of requests into a group link

found in the design of gateways stage C (2026-11-15). a group link is
reusable and can go far. a holder of the link, also with no access to the
server, can post until the box has 64 open requests (rows with no answer);
a real joiner then gets `quota`. a post makes no storage beyond the box
limit, so the gateway is safe; the group is not. the refusal answer is done
(stage D1): a reject frees the slot at once. still open: a limit for each
poster that does not link posters.

## documents for users

the owner asked on 2026-11-10 for documents for users, for the site and for
GitHub. they go into `docs/user/` as Markdown, so the text changes with the
code in one commit; a site can come from the same files later. first:
install, the first chat, the comparison of the verification code, "the key
of the peer changed", groups and invitations. devices come after stage 2 of
the devices spec, when the link flow exists.

the owner asked on 2026-11-14 for a page on servers and access, in plain
words. the answer that the owner got in the session is the base of it. the
page must say:

- how people get onto a server: the operator sets up and starts the server,
  makes voucher codes (`tnomd --voucher N`), and gives one code to each
  person; the person puts the code into the client and gets a registration
  and tokens. what "redeem a voucher" means, step by step, and that a used
  code works for nobody else.
- the difference between the codes that a person sees: `ims1:` (one shared
  secret, as many uses as you like, goes away in stage E), `imv1:` (one
  use, one person), and `tnom:` (a contact, a group, a device link). see
  the table of the codes in `docs/protocol.md`.
- who can invite: a personal invitation holds the right (`IMINV010`), and a
  person has a budget of invitations. a group link or a contact code gives
  the chat only; a person with no access asks for it in a chat.
- servers do not sync and do not know each other. the client holds a list
  of servers, connects to each one, and shows the chats of all of them in
  one list. each chat is on one server; the Info of a chat names it.
- a person who is on one server already and gets a voucher of a second one:
  the same profile gets the second server; no new identity, no move of
  chats. the registrations and the limits are separate for each server. a
  chat with a person is on a server that both can use, and a group is on
  one server that each member can use.
- one server down stops only its chats. a move of chats between servers
  does not exist yet.
- what a server can see: two servers cannot tell from their registration
  records that one person uses both; each server sees the network address
  until the Tor transport exists.

write the page when stage E gives the screens (the "+" menu for a second
server), and keep it true to the code of that time.

## chats with the same name

found by the owner on 2026-11-14 (GUI): a profile can hold two chats with
the same shown name, and the list shows no difference. a person can write a
message into the wrong chat. this is a risk for the person, not only a
comfort problem.

two sources of an equal name: the person gives an existing name to a new
chat or in a rename; or the name comes from outside, because the owner of a
group sets its title and can use the name of a chat that the person has
already, by chance or to deceive. since stage D the note of the creator of
a direct code names the receiver's chat too (the chat takes the note as its
label), so this is a third name from outside.

owner decision 2026-11-14: the shown name of each chat is different from
the others in one profile. the chat that came into the list of the client
first keeps the name with no mark. each later chat with an equal name gets
a mark, for example "Name (2)". the order is the order in which the chats
came into this profile, not a time that another person states.

owner decision 2026-11-14: a name that the person types and that exists
already is refused ("a chat with this name exists already"), in a new chat
and in a rename. the mark is only for a name that comes from outside. the
button "Create" of the GUI is not active for such a name.

proposals, not decided:

- the rule is in the core (`client/names.rs`), so that `tnom-gui` and
  `tnom` show the same names; the real title of a group stays in its Info.
- two names are equal after a fold of the case, a trim and a merge of white
  space, and Unicode normalization. letters of different scripts that look
  the same (Latin "a", Cyrillic "а") are a later step.
- a warning at the moment when a chat with an equal name comes into the
  list.
- a sign of the kind of a chat in the list. today each row has a circle
  with the initials of the name, and its color comes from the chat ID (8
  colors); a direct chat and a group look the same. proposal: a circle for
  a direct chat and a square with round corners for a group in `tnom-gui`;
  a first character in `tnom`.

this work needs a spec before a plan.

## gateways stage B follow-ups

- a `gateway` event goes only after a redeem. an enrollment secret that
  `set_enrollment` replaces on one device does not reach the others. to do:
  send the same event there.
- a chat that a linked device joins has `paid` off, so the device sends its
  enrollment (when it holds one) for the join box of a log that a token
  paid. the server accepts it. to do: put `paid` in the offer.
- a device with an old build ignores the `gateway` event. it also drops the
  offer of a chat on a second gateway, because the parse of the offer
  fails, and the primary sends an offer only once, so after the upgrade the
  chat never comes. to do: a re-offer, and show the reason in the transfer
  list of the primary. second case: a new device that is not the primary
  sends `root` for its own chat on a second gateway to an old primary; the
  old primary drops it, and the adopt stays at `RootSent`.
- a way to export the two lists of a split as a proof that a person can
  show to others.
- a rule against key changes before the end of a period: a gateway that
  makes a new list for each person in turn is not found today.
- a lost reply of `Redeem` keeps the voucher (the pending secret), but the
  first batch of tokens of that reply is lost: the probe `Issue` gives a
  new batch, and the server counts both in the budget. a start by another
  way (`initialize` with a server code, `initialize_from_link`) over a half
  voucher state drops the pending secret, and the voucher is lost with it.
  a `take_grant` that sets a registration does not clear a `pending` secret
  of the same gateway; the stale secret is never sent, because a registered
  gateway refuses a second redeem, but if the server used that try, its
  voucher is lost. at the first start of `tnom`, `Lost` shows as "Unlock or
  setup failed" or "Setup failed; unlock to retry", so the person is not
  told to try the same code again, and may choose a link or a server code,
  which drops `pending`. to do: show the `Lost` text on the first-start
  form; say in the README that the sentence about a server that did not
  answer holds for a profile (`Command::Redeem`) only; make the text of
  `Lost` say that the code is kept.
- a narrow race can drop `pending` while the server still commits: a reply
  is lost by a timeout while the first `Redeem` still waits in the server,
  the probe gets `Unauthorized`, and the retry of `Redeem` gets
  `Unauthorized` (a damaged right) or `Quota`, so `pending` is cleared;
  then the first `Redeem` commits a registration that nobody holds. it
  needs a server slower than the client deadline. to do: keep `pending`
  after such a refusal when the try began with a probe `Unauthorized` that
  followed a lost reply.
- a resumed first start (`initialize_with_voucher`) compares only the pin
  and keeps the endpoint of the stored state, so a code with the same pin
  and a new endpoint (a moved server) goes to the old endpoint and gives
  `Lost` each time. to do: take the endpoint of the code when the pins
  match; the pin is the trust anchor.
- `initialize` and `initialize_from_link` overwrite a finished profile,
  because `has_foreign_records` is false whenever a state exists. this goes
  against `docs/storage.md`. the callers run setup only after
  `Client::connection` gives none. to do: the `unfinished` guard that
  `initialize_with_voucher` has.
- `post_join` fails on `self.mailboxes.get(...)` before the request, so the
  post was surely not sent, but `join` keeps the log and loses the place.
  to do: map that error to a form that `join` treats as a refusal.
- a pending log for a new chat: `create_log` spends the token before the
  chat is saved. a failed request after it is taken back (`drop_new_log`),
  but a crash or a lost connection between `settle` and the save still
  loses the place. to do: save the log, the manage token, and `paid` as a
  pending log in the transaction that removes the token, and delete it at
  the next sync. look at the self log of `create_self` with this item.
- unlinkability by connection (threat model a4): `pay` sends `issue` and
  then `create_log` on one TLS connection, so an operator links a refill to
  the next new log. to do: a separate connection for `issue`, `redeem`, and
  `exchange`, and a refill that does not run just before a spend.
- each pasted code with a new pin adds a gateway to the profile for good,
  also with no access (`gateway_of`). junk codes grow `gateways` with no
  limit. to do: add the gateway only after a request succeeds, or keep at
  most N gateways that have no secret.
- the halt of a voucher path is not kept: the check runs on a copy, so for
  an enrolled profile that redeems the person sees `Invalid` and no proof
  is kept. to do: copy `halted` into the real entry when it exists.
- two devices that redeem different vouchers on one gateway at the same
  time keep two registrations of one person (`take_grant` never replaces a
  held registration). nothing breaks, but it goes against one registration
  for each profile on each gateway.
- `Redeemed::apply` replaces the stock `chat` of the gateway. to do: extend
  it, after a check that this is right for an enrolled profile.
- a client clock that is ahead of the server sends `token_keys` in each
  pass for each gateway (`refresh_due`): one request for each pass and each
  gateway.
- a test of `stored_list` after a certificate change (the change of the
  certificate also changes the pin, so the path is rare).
- `Client::create_self` after a voucher start drops its error with no log
  line; a later link makes the group. `im-core` has no log facility, so the
  same holds for the error of a refund and of `drop_new_log`.
- after a timeout of `CreateJoinBox` the clean-up sends `DeleteLog` with
  its own deadline, so the person can wait two deadlines before the error
  shows.
- `halts()` reads each `NoAccess` as a halt. the callers skip gateways with
  no registration, so no case is wrong today.
- tests of the voucher redeem (stage B, task 11): the `Unauthorized` branch
  of the probe before a held `pending` (a crash or a lost request between
  the save of `pending` and the server; no fault drops `Redeem` before the
  server today): one `issue`, one `redeem`, `registered`, the stored
  registration is the injected secret, `pending` is null. the refused save
  after a good reply (`finish` gets `ProfileFull`): `pending` stays,
  `redeem` ran once, and a retry after space is freed gives `registered`
  with no second `redeem`. the test
  `a_lost_join_post_reply_keeps_the_reply_log`: a second assert that alice
  took the request, so that `problem == None` does not pass when alice
  never read it.
- tests: the root path on a device B and `find_or_add` from an offer; a
  `Refunded` reply with a key that is not current; `log_is_read` checks
  `!Ok` and not the reason; a halt inside `refill` with an enrollment that
  pays (`pay`); the new-device paths that skip a reply with a bad first
  grant (`await_link_welcome`) and the reject of a link without a secret
  (`confirm_link`).
- the key-check block is copied in `refill` and `delete_log`: one function.
- `flush_self` blocks between the local delete and the return (from before
  stage B).
- if the server deletes a log for `DeleteLog` and the reply is lost, the
  place is lost for good: the chat is deleted already and a retry gets
  `unauthorized`.
- a device with a registration and no enrollment cannot make a join box for
  a log that an enrollment paid: the server refuses a free box for a log
  that no token paid, and `box_payment` gives none. it cannot happen while
  the link grant carries the enrollment; it becomes real when the
  enrollments go (stage E).
- a `DeleteLog` for a direct chat still in `Stage::Creating`, or for a
  group of one, ends the join of a person who holds the code already or
  whose request waits in the join box, with no word to that person.
- the screen of a halted gateway, with the resume action
  (`Command::ResumeGateway`): stage E.
- a test that injects a keys record of a peer, to show in one test that a
  list with a bad signature in a chat changes nothing (the unit test
  `a_told_list_with_a_bad_signature_is_ignored` covers the check).

## gateways stage C follow-ups

- large groups and welcomes: a welcome carries the ratchet tree, so it
  grows by a few hundred bytes per member. with `MAX_ANSWER` of 92160, a
  group of about 150 to 300 members (estimate, not measured) cannot admit
  by a link answer. an oversized welcome is found only after the add
  commit, so the leaf of the joiner stays in the group (same class as the
  pending-commit item of version 3). the joiner gets no refusal: it waits
  until the answer expires and then sees "The invitation ended with no
  answer". to do: the tree out of band, or a size check before the commit,
  and a refusal for the joiner. the manager now sees "This group is too
  large to add a person by a link" (`Problem::GroupTooLarge`). the removal
  of stage D for a welcome that finds its slot answered (`refused_joiners`)
  can also remove this leaf.

- direct join: the read token and the request are not saved before the post
  (`client.rs`, `join`). after a lost reply the creator adds an orphan
  request, the code is used, and the retry of the joiner gets `Used`. a
  saved attempt as in the group join would fix it.
- a test for the flush with a down gateway and a waiting welcome (an
  `Answer` to a down gateway must not stop the outbox of other gateways);
  no fault helper drops only `Answer` today.
- a v3 pending commit with a `Target::Log` welcome is cleared (the welcome
  has no place), but the merged commit leaves the leaf of the new device in
  the self group of D1. that device never joins and counts toward
  `MAX_DEVICES`. the `Upgrade` case of `send_link_welcome` does the same:
  it clears `pending` after the commit merged, so the welcome is lost. to
  do: remove such a leaf, or let D1 show it as a device that never joined.
- `finish_add` appends the commit to the chat log again on each retry; a
  persistent `Quota` on the `Answer` adds one duplicate commit record per
  sync (receivers skip them).
- access asks: two devices of the asked person that both answer before they
  read each other send two grants; the asker takes the first, and the right
  of the second is lost with its budget. a final redeem failure of a grant
  (for example `Used`) clears the grant with no line for the asker; the
  screens of task 11 can show it. the asked device sends the grant record
  at the next sync, not in `answer_ask`.

- task 13: `/join` of a personal code on a profile with no registration
  that finds the right used shows no notice (`Client::right_used` is read
  only by the first start). the worker could send the notice after
  `Command::Import`.
- task 13: the sheet of a personal invitation tells "ends in 24 hours" by a
  flag of the view, not by the code. a code pasted back shows the plain
  text.

- server, `gateways.rs:182-197`: a dead path in `Mailboxes::features`.
- server, `lib.rs:413`: the `upgrade` and `invalid` refusals skip the
  request log and the statistics.
- server, answers: `PostJoin` has an inline purge that repeats
  `purge_requests` (`lib.rs:960`); the retention sweep runs only on
  `CreateLog`, so a row can stay past 14 days; `FetchJoins` lists before
  the purge; the total-limit check in `check_room` runs before eviction.
- server, rights: a spent invitation row keeps its `expires_at` for good (a
  lasting record of invitation times); sweep spent, ended rows. a redeem
  after the end gets `expired` until the sweep, then `unauthorized`.
- server: a database of version 3 opens and then fails per request (no
  column). tnomd should refuse it at start with a clear text.
- tests: no case that the daily ceiling refuses a made right and leaves the
  right usable; no `im-wire` round trip of `MakeRight`, `Balance`, and
  `Reply::Answer`; no test that `ContactCode::read` maps a newer `IMINV` to
  `JoinProblem::Newer`; the closure `rights` in `tests/access.rs:623` runs
  the clean-up and drops the result; the evidence test of focus 4 (a member
  who never stores the ask) is weaker than its name; no evidence case of a
  grant to another own device; no end-to-end test of an ask in a direct
  chat from a profile with no access; no test of two `create_invitation_on`
  calls, and the `Used` test does not show that there is no second
  `make_right`; no test of the `Start::Code` used-right branch.
- `tnomd` real process: the apart connection of `make_right` sends no
  `hello`; `prove_first_chat.py` passes, but check this path with an old
  and a new server pair.
- the split check by a code depends on key period starts that the gateway
  controls; the signed-list counters stay the real guard. an ended right
  keeps its secret until the next `make_right` on that gateway. the apart
  connection of `make_right` does not mark a gateway down on failure.
  `AccessRight` derives `Debug`; `encode_bytes` checks the endpoint length
  only with `debug_assert`.
- a code pasted back as a join box shows "older version" for a current
  `IMLNK003` and for a damaged link code (`contact.rs:167`).
- `Start::begin`/`initialize_from_code`: a refused code leaves MLS identity
  and group records orphaned in the vault. an orphan join box stays when
  `make_right` fails after `CreateJoinBox`.
- state and sync: the number `0` means "not stored" (`state.rs:356`,
  `sync.rs:632`); use `Option<u64>`. a dead answer number is polled in each
  sync for up to a day.
- flush: an `Upgrade` answer drops the welcome, so the joiner sees nothing
  until `WELCOME_WAIT` and the leaf stays in the MLS group; a `Quota` on an
  `Answer` blocks the chat and sets no chat problem; a vault error after an
  `Answer` counts as a network error; an old join closed at load shows no
  problem text; a direct join with no `pending_join` may get `Upgrade` each
  sync on a gateway without `answers`; `send_answer` drops an item on
  `Unauthorized` or `Invalid` with no chat problem.
- home gateway: `set_enrollment` checks and writes the first gateway, not
  `home()`; `retry_self` checks the mark only on today's `self_gateway()`
  and `self_wanted` is never cleared; `want_self(id)?` in the redeem can
  fail after a good registration; `Snapshot.server` shows the first
  gateway, not the one of the self group. `chat_balance` still finds the
  gateway by display name. the new-chat server choice and its registration
  check now use the selected gateway directly.
- `contact_on` is not cleared on a failure, so a later group `/invite` says
  "Code made on <old home>".
- access asks: the asked device sends the grant at the next sync; the grant
  check refuses a grant that could reuse a kept paid right; an offline yes
  fails at once; an unreachable grant endpoint costs up to 10 s per sync
  for up to 7 days (backoff); `transient` counts each untyped error as
  transient; `AccessCancel` of an ended ask returns `Ended`;
  `Purpose::AccessAsk` also covers refuse and cancel; `leaf_of` equals
  `member_id`, and the access receive arm is in `sync.rs` and `group.rs`.
- screens: the balance can be 2 h stale, and a failed read waits an hour;
  `Banner::text()` has the placeholder "Access" for an ask; `/status` lists
  only registered gateways; `note_asks` gives notices on the first
  snapshot; the TUI shows no lasting line for an own open ask; `hint_for`
  compares strings and `EnrollmentRejected` as a chat problem shows no
  `/enroll` in the TUI; the off access choice drops the server name, and
  the TUI refusal at 0 omits the next day.
- a kept stored right is handed out with its original `expires_at`; the
  half-life rule of `reusable()` now holds for every life (document it in
  `make_right`); code integrity rests on the channel (say so once in
  `protocol.md`).
- `tnomd` vouchers: the voucher `String` is not `Zeroizing` and a comment
  overstates the wipe; `magic_of` relies on 12 base64 characters being 9
  bytes.
- `im-evidence` has a `base64` dev-dependency only for one test. the pair
  type and the devices-only set are written twice (`state.rs:311`,
  `transfer.rs:616`). `send_link_welcome` uses `first_mailbox` and not
  `mailboxes.get` (`devices.rs:1015`); `devices.rs` grew past 1000 lines
  (move D2 post and fetch to a module); a retry of setup in one session
  overwrites a kept attempt; the `new_identity` rows stay in the vault
  after a rollback (before stage C).
- a voucher in the message field of an open profile: "Join this code" in
  the GUI and `/join` in the terminal take it, but the join fails, because
  no screen redeems a voucher in an open profile yet (stage E). to do: a
  text of its own for a voucher until the redeem screen exists
  (`crates/im-app/src/commands.rs`, `secret_kind`).

## files and pictures

owner decision 2026-11-20: files go to a separate file store on the server,
not into the chat log. the log has records of at most `MAX_ENVELOPE` (128
KiB), 64 MiB for each log, and 14 days of retention; chunks in the log
would push the messages out.

- the client encrypts a file with a random key; the chat gets a record
  `App::File` with the version, the ID, the name, the type, the size, the
  key, and the hash. the server keeps only the ciphertext.
- the store is a change of the server protocol: operations to put and read
  chunks, a feature name in `hello`, a quota, a retention, and a payment by
  tokens, with no link between the sender and the readers.
- the operator must be able to clean the store (retention, removal of
  unread or old files) and to grow it: more disks, and a shard of the store
  over more machines. the design must not tie a file to one disk or one
  process.
- an old client shows a file record as "a message from a newer version"
  (stage D, task 1).
- size of the work: a stage of its own, about the size of stage C.

## server statistics and backups

owner request 2026-11-20: the operator needs anonymous numbers about the
server, and copies of the database for a restore.

today `tnomd` writes `stats.json` (mode 0600) every `STATS_EVERY`: the live
logs, the stored bytes, the total limit, and a row for each day
(registrations, tokens issued and spent for chats and invitations,
exchanges, refunds, quota refusals); `tnomd --stats` reads it
(`crates/im-server/src/stats.rs`).

statistics, to add:

- the server knows no persons, only registrations and logs. "users" can
  only be counts of registrations: new each day, and active (a registration
  that got tokens in the last 7 and 30 days), never a list or an ID;
- records: appended each day, stored now, removed by the retention each
  day; stored bytes by kind (logs, join boxes, answers, file store later);
- join boxes and requests: open requests, answers each day, requests that
  ended with no answer;
- invitations: rights made, redeemed, ended unused;
- load: connections and requests each day, refusals by code (`quota`,
  `upgrade`, `unauthorized`, `invalid`); see the point "statistics" in
  "gateways stage A follow-ups";
- health: the database size, free disk, the age of the last backup;
- an export for monitoring (for example a Prometheus text file or endpoint
  on localhost only).

rules: counts only, by day, no time finer than a day, no row for one
registration or one log, so that the numbers cannot link a person to a
chat. small counts (below 10) can show as "<10".

backups, to add:

- `tnomd --backup PATH`: a consistent copy while the server runs (SQLite
  `VACUUM INTO` or the online backup API), with the key files and the
  config; a schedule and a count of kept copies in the server config.
- the copy holds only what the server holds (ciphertext, hashes, token
  keys), but the token keys and the TLS key are secrets: the copy needs
  mode 0600 and encryption at rest (for example with `age`).
- a restore rolls the server back in time. the threats to handle: spent
  tokens and rights are usable again (a double spend), logs lose their last
  records (clients see `history_differs` or missed records), and join boxes
  lose answers. to do: a restore records a "restored at" mark, refuses
  tokens of key periods that were in use after the copy, and clients get a
  clear problem text.
- `tnomd --restore PATH` with checks: the schema version, the server pin,
  and a refusal to start over a newer database.
- no export to JSON or base64 for backups (owner, 2026-11-20): the SQLite
  copy is portable, `sqlite3 db .dump` gives a text form, a text export of
  ciphertext grows by a third, and it puts the token keys and the TLS key
  into a text file. a logical export (JSON lines with a format version,
  binary fields in base64, streamed, encrypted, with a checked import)
  comes only with the first migration that needs it: the file store on more
  machines, another database, or a schema that cannot change in place.

## operator commands while the server runs

owner request 2026-11-21: make vouchers with no stop of `tnomd`.

today `tnomd --voucher N` (and `--rotate-token-keys`,
`--rotate-enrollment`) opens the server profile itself. the profile has one
lock (`ProfileBusy`, "The profile is in use by another program"), so the
operator must stop the server, run the command, and start the server again.
each stop drops the connections of all clients.

to do: the running server takes operator commands on a local control socket
(a Unix socket in the profile directory, mode 0600, owner only; no TCP).
`tnomd --voucher N` then sends the command to the running server when one
runs, and opens the profile itself only when none runs. the same path
serves `--stats` (live numbers in place of the file), the key rotation, and
later `--backup` (see "server statistics and backups").

owner decisions (2026-11-21) on the access to the socket:

- the socket is local only, mode 0600, in the profile directory.
- with no password: read-only commands. the statistics (see "server
  statistics and backups"), the status of the server (version, uptime,
  connections now, the database size, free disk, the age of the last
  backup, the key periods and when they end), and a self-check (the
  database opens and passes `PRAGMA quick_check`, the TLS certificate and
  its end date, the token keys of the current period, the free disk above a
  limit, the clock, the last errors by kind).
- with the profile password: each command that makes or changes a secret or
  the state: `--voucher N`, `--rotate-token-keys`, `--rotate-enrollment`,
  `--backup`, `--restore`. the client of the socket asks for the password
  each time; the server checks it as at the start (the vault key
  derivation) and keeps no session. a wrong password gets a delay, and a
  count of failures goes to the log and the statistics.

open points: a log line for each command with no secret in it; the output
of codes and QR codes through the socket (the codes must not go to the
log); a lock, so that two commands that change the state do not run at the
same time.

## old flags of the programs and the server

owner request 2026-11-26: list the flags and environment values of `tnom`,
`tnom-gui`, and `tnomd`, find the ones that no current path needs, and
remove them, with their code, tests, and documents.

candidates to check first: the enrollment flags and values (`tnomd --setup`
output of the enrollment secret, `--show-enrollment`,
`--rotate-enrollment`, `TNOM_DEBUG_ENROLLMENT`, and `/enroll` of the
clients), since a profile starts by a voucher or an invitation now (stage
E); the old code forms that only give "older version" (`imv1:`); and each
flag that only a test or a debug path uses. for each flag: who uses it (a
person, a script, a test, the service guide), and whether a removal changes
the data or the protocol. the result goes into README.md and the matching
documents, as each flag has its default and an example there.

## removal of the enrollment

the enrollment (the shared secret of a server, the `ims1:` server code,
`/enroll`) has no use now: a profile starts by a voucher or by an
invitation. each profile in use started so, and all of them are test
profiles. 0.1 is not released, so the wire and the server database can
still change. this item takes the place of the change of the server code
from `ims1:` to `tnom:` (see [plans](superpowers/README.md)): with no
enrollment, there is no server code to change.

ideas for the spec:

1. `tnomd --setup` shows one voucher for the operator in place of the
   secret, so the server and its first client still start with one command.
   this is the main question of the spec.
1. no shared code for a group of friends comes back: the invitations of
   each person, with their budget, do this. a voucher for many uses only on
   a real request.
1. no migration and no compatibility path for a profile that started by the
   secret. the server reads an old server profile and ignores the stored
   secret, so a live server keeps its database and its chats.
1. tests: the common setup of `crates/im-evidence/tests/common/mod.rs`
   starts each client by a voucher (`redeem` and the VOPRF tokens), not by
   the secret. measure the change of the test time. no path only for the
   tests: the tests use the path of the people.
1. remove together: the wire request `CheckEnrollment` and the `enrollment`
   field of a new log; `tnomd --show-enrollment`, `--rotate-enrollment`,
   and the secret in the `--setup` output; `/enroll` of the clients; the
   server code at the first start; the old voucher form `imv1:`;
   `TNOM_DEBUG_ENROLLMENT`. the item "a device with a registration and no
   enrollment cannot make a join box" of stage C follow-ups goes away with
   it.
1. documents: ABOUT.md (one kind of code at the start), the table of codes
   in [protocol](protocol.md), [usage](usage.md), a1 of the
   [threat model](threat-model.md), the two notes on the enrollment in
   [release](release.md), the
   [manual check of tnom-gui](evidence/gui-manual-check.md), and
   [`scripts/prove_first_chat.py`](../scripts/prove_first_chat.py).
1. order: after the GUI defects of
   [GitHub Issues](https://github.com/crazybrake/tnom/issues), before the
   live checks of 0.1, so that the live checks use the start of the
   release.

## a paid source of vouchers (Lightning or Cashu)

an idea, not a plan. a gateway can sell vouchers for a paid Lightning
invoice, or for Cashu ecash (blind signatures, as the access tokens). the
protocol does not change, because the voucher is the point of entry. open
points: the link of a paid invoice to the redeem by connection and time
(threat a4), the custody of funds, and the law. (owner, 2026-11-19)

## the screen of a new invitation code

found by the owner on 2026-11-19 in the GUI, after stage C. three points
about the screen that makes a contact code or an invitation with access:

1. the code after "close": the sheet has the buttons "Copy" and "Close".
   after "Close" with no copy, the person cannot find the code again. to
   do: decide where an unused code shows again (for example in the chat
   that waits, or in a list of open codes), or ask before the sheet closes.
2. the "Copied" label: after a copy, the button text changes to "Copied"
   and the sheet stays open; the person cannot tell if a second press
   copies again. to do: keep the action clear (the button copies on each
   press; "Copied" shows for a short time only).
3. no way to cancel: a person who changes their mind has no "Cancel" that
   makes nothing. today the code (and its chat and join box) exist already
   when the sheet opens. to do: a cancel that makes nothing, or a cancel
   that deletes what was made (a spent invitation cannot come back; say so
   before an invitation with access is made).

## prioritize saved notes during initial history transfer

owner request, 2026-12-13: personal notes should arrive before the bulk
history of ordinary chats when linking a new device. keep live message
delivery responsive while history moves.

code check: `history_move::chat_list` already places saved notes first, and
`next_part` follows that order. however, `due_devices` waits for all chat
transfers to finish before starting automatic history upload. the receiver
also waits for offered chats before downloading history. see the stage 3c
part 3 follow-up about a chat in `Waiting(OldPeer)` holding back all
history.

check whether saved notes can arrive independently of unfinished ordinary
chat transfers. this needs a transfer design; no scheduling change is
approved here. saved-first order alone does not prove a transfer starts or
finishes on live devices.

connection/history visibility is implemented in the
[all-client visibility stage](superpowers/plans/2026-12-13-sync-visibility.md).
the owner confirmed that history eventually arrived; the earlier delay was
not diagnosed. automated checks cover per-server state and history waiting.
a live mixed-server check is still needed: one server reachable and another
unavailable. keep completed work while retrying unavailable work, and do
not mark a whole profile ready because one server connected.

## acknowledge a history request when no entries can move

tracked in
[GitHub issue #65](https://github.com/crazybrake/tnom/issues/65). reports,
evidence, and acceptance are maintained in the issue.

## chat-list tabs or folders

owner request, 2026-12-13: organize chats in the user interface with tabs
or folders. iOS now groups its current list into server sections; tabs and
folders remain open work. provide views by server, by chat kind (groups and
direct chats), a custom selection made by the user, and All for all chats.

whether these are tabs, folders, or another presentation remains open. this
is a backlog idea; no implementation is requested yet.

## chat map: a second view of the chats on iOS

owner request, 2026-12-25: show the chats as circles of different sizes and
colors on a map that a person moves and zooms. the owner tried a throwaway
UIKit prototype with invented chats on an iPhone and liked the idea. the
map is a second view; the chat list stays the main one.

behavior that the prototype settled:

- the size shows where something happens now: each message has a weight
  that halves in a fixed time (6 hours in the prototype), on a logarithmic
  scale with a smallest and a largest size. unread messages have their own
  badge and do not change the size.
- each circle has a home point that only the person changes. a circle that
  grows pushes its neighbors; they come back when it shrinks. the layout
  always starts from the homes, not from the last frame, so the circles do
  not drift. new sizes wait while a finger is on the map.
- the map has no edge: a person groups the circles by topic at any place,
  and the places stay after a restart.
- one finger moves the map, a pinch zooms, a tap opens the chat, and a drag
  after a hold moves the circle.
- the zoom changes the content: initials or a picture, then the name and
  the last message, then the last messages as if under a magnifying glass.
  the circle stays a circle at each zoom, and the messages under the glass
  do not scroll.
- a person can put a photo or an icon on the circle of a chat. the picture
  is round at each zoom.
- light and dark themes.

open points:

- the map needs a bridge that gives the chats and the messages to UIKit. it
  comes after the native chat list of the
  [native UI direction](#native-ui-for-the-ios-client), or together with
  it.
- a look through the glass must not mark messages as read; only an open
  chat does. confirm this rule.
- a hold with no move can open the chat menu (picture, mark as read, mute).
- keep the pictures and the homes in the encrypted profile. decide if they
  go to the other own devices. the pictures are for this person only,
  unless decided otherwise.
- accessibility: VoiceOver, large text, and Reduce Motion.
- the place of a new chat, and the relation to
  [tabs or folders](#chat-list-tabs-or-folders).

## the chat list in a narrow window

wishes of the owner, 2026-11-19, for `tnom-gui`:

1. one mark of the chosen chat: in a narrow window that shows only the list
   of chats, the arrow keys move a second frame next to the chat that is
   chosen, and two marks confuse the person. to do: in a narrow window,
   show no second frame (or no arrow-key move in the list, as Telegram does
   in that mode). in the wide window (the list and the open chat together)
   the frame may stay.
2. a move into a chat on macOS: in a narrow window, opening a chat has no
   animation. the iOS entry and back gestures are tracked in the
   [iOS chat entry plan][ios-chat-entry].

[ios-chat-entry]: superpowers/plans/2026-11-21-chat-list-recency.md

## iOS transitions for full-screen panels

owner request, 2026-11-28: panels that take most of the screen, such as
chat Settings, should open with a swipe-style transition that keeps the
previous screen visibly connected to them. the owner reports that the
current left-to-right opening animation is choppy. review and smooth the
transition in the simulator before checking it on the phone.

## messages and keys in the GUI

wishes of the owner, 2026-11-19, for `tnom-gui`:

1. keys for actions: each action of the person has a key, and the main menu
   of macOS lists each action with its key in the matching menu.
2. no selection in the message list: a frame on a mouse click and the
   selection of messages have no use. to do: remove them (the selection
   mode of deletion stays a mode of its own).
3. no blank edges in a message: a sent text loses its leading spaces and
   line breaks, and its trailing spaces and line breaks, so that a chat has
   no empty lines (also in the owner's `TODO.md`). do it in the core, so
   that the terminal client does the same.
5. clear a chat: moved to "edit the message list in the GUI".
6. the sender name in a group bubble is bold, not only a little smaller
   than the text (today `text_sender` in
   `crates/im-gui/src/views/theme.rs`).
7. search marks the found text (owner, 2026-11-21): now the search bar only
   moves the feed from one message with a hit to the next. to do: mark each
   match of the query inside the text of each message on the screen, and
   the current hit in a stronger color. the hits come from
   [`search.rs`](../crates/im-app/src/search.rs) (`Hit` holds the message
   and the byte start of a match; the length comes from the query, see
   `match_length`); the feed is
   [`views/feed.rs`](../crates/im-gui/src/views/feed.rs). the terminal also
   marks only the whole message of the current hit
   ([`view/feed.rs`](../crates/im-tui/src/view/feed.rs)); do the same there
   if it costs little.

the reply with a quote is in the section "reply to a message" (stage E).

## the look of the GUI as a theme

iOS update on 2026-11-30: System, Light, and Dark now apply coordinated
palettes to text, surfaces, fields, buttons, selection, and message
bubbles. text contrast has a 4.5:1 regression test. the remaining theme
work below concerns layout/style literals, desktop controls, and theme
files.

wish of the owner, 2026-11-19: the look of `tnom-gui` (the forms of the
elements, the colors, the shadows, the fonts, and the like) lives apart
from the code, as a theme, and is not written into each view.

today: `crates/im-gui/src/views/theme.rs` holds some sizes (`Tokens`:
spacing, two radii, heights, text sizes) and a few colors, and the views
also use the colors of `gpui_component` (`ActiveTheme`). but the views
still write about 100 colors and sizes by hand (`rgb(..)`, `hsla(..)`,
`px(..)`), against 16 uses of the tokens (a count on 2026-11-19).

to do: one theme with all values of the look (colors for light and dark,
radii, shadows, fonts and their sizes, spacing, the shape of each kind of
element); each view takes its values from the theme only; a check (a test
or a lint) that finds a literal color or size in `crates/im-gui/src/views`.
later: a theme from a file, so a person can change the look with no new
build.

## the terminal client with no chats

wish of the owner, 2026-11-19, for `tnom` (the terminal client): a profile
with no chats still opens the panel with the list of chats, and the panel
is empty. to do: with no chats, show no list panel; show a short hint in
its place (how to make a chat or enter a code), and show the list when the
first chat comes.

## panels and the input field in the terminal client

wishes of the owner, 2026-11-19, for `tnom`:

- `/members` opens a panel, and the panel goes away before the person types
  the next command, so the person cannot see the names while they type, for
  example, `/alias`.
- while a panel is open (the members, the list of chats), the input field
  shows its cursor, so the person thinks that they can type there.

proposal (the owner fears that output in the common area mixes with the
chat):

- the answers of commands for information (`/members` and similar) go into
  the common text area as local lines: another color and a mark, not stored
  in the history of the chat, gone when the person opens another chat. so
  they stay in view and do not look like messages.
- a panel that takes keys (the list of chats, with the arrow keys) hides
  the cursor of the input field and shows "Esc closes".

## the first name of a renamed chat in the GUI Info

wish of the owner, 2026-11-19, for `tnom-gui`: after a local rename, the
Info of the chat does not make the first name clear (the title of the
group, or the name of the person). to do: under the field "Chat name, only
on this device", show "Original name: NAME" when the local name is another
one, so the person sees both. see also "chats with the same name".

## the code envelope follow-ups

found in stage D, task 7 (2026-11-20).

- a link offer of a build before the envelope has no stored envelope salt
  (`LinkOffer.salt`); each view seals its code again with a new salt, so
  the shown text changes until the offer ends (at most 10 minutes).
- a damaged link code (a `tnom:` word of 64 or more base64url characters
  that does not open) is classified as a chat code (an invitation), not as
  a link code. with the setting `code-warning` off it goes into a chat with
  no warning, while a link code that opens is always refused.

## stage D final review residuals

found in the re-review of the final fix wave of stage D (2026-11-20).

- ghost leaves that remain: a welcome that gets `unauthorized` (another
  manager rotated the manage token between the merge and the flush) is
  dropped with no remove; a first try that never reached the server and
  then meets a refusal of another device gets `conflict` on the retry and
  removes nobody (the "lost reply" limit). the oversized welcome is in
  "large groups and welcomes".
- `remove_refused` (`client/group.rs`) returns an error other than
  `NotAllowed` as is; a repeated error stops `sync_group` of that chat
  before `read_boxes` on each pass, and `refused_joiners` has no retry cap.
- the joiner of a refused welcome is `root_of(package)`, not
  `StoredRequest.member`. a package with a device-link extension names its
  root, so the remove takes the whole person; only that person's own device
  can make such a package. use the member of the request.
- terminal: `/join` typed in the search prompt (`saved_draft` set) joins
  with no preview (`crates/im-tui/src/app.rs`).
- `crates/im-app/src/commands.rs:347`: a comment line of 88 characters
  (`rustfmt.toml` sets 75).
- deferred minor findings of the task reviews of stage D, still open:
  - core: `seal_request_bytes` is `pub` with `doc(hidden)`; the
    `request_symbols` test vector is captured from the code itself;
    `waiting_code` parses the key package on each snapshot.
  - refusal: `reject` fails as a whole when `seal_refusal` fails (it must
    drop the request anyway); `join_reject_tells_the_joiner` does not
    assert the answer on the server; no end-to-end test of a refusal for
    another package; `close_old_joins` closes an old attempt with no line.
  - join screens: the GUI sends a typed note with a direct join when the
    code changes from a group code to a direct code (the core ignores it);
    no test of a wrapped code with the note on its last line; the GUI
    preview runs on each render; `MAX_JOIN_CODE`, `MAX_CODE`, and
    `MAX_TEXT` are three constants of 4096; a wrapped old or newer code
    with a note is not joined.
  - envelope: the largest code wrapped with short lines is refused (inner
    white space counts in the 4096 guard); no direct tests of nonzero
    padding, a bad length, or a valid tag at a foreign size; `plain_magic`
    does not clean a wrapped text; the guard counts bytes; the base64 chunk
    buffer and a failed-decode buffer are not zeroized.
  - codes: `link_device` returns a plain `String`; a non-UTF-8 note makes a
    direct code invalid (it should read as no note); a note with spaces at
    its ends shows them; no test that an invalid chat name makes nothing on
    the server; no test of the preview line text; no test of the
    oversized-welcome path.
  - warning: `crates/im-tui/src/view/frame.rs` shifts the layout chunks by
    one; a damaged personal code gets the text of a chat code; the GUI
    paste of a server code lost its hint "Settings > Server";
    `the_code_warning_is_on_in_a_new_profile` checks only `AppState`; a
    slash line with a space before it is a message (it still gets the
    warning); the GUI switch of the warning is in the Devices window,
    because an open profile has no settings screen.

## file references as links in the documents

on 2026-12-12, `rumdl check --no-config` (with MD013, MD033, and MD041
disabled) also found 24 existing findings in the [README](../README.md),
[feature map](features.md), and [protocol](protocol.md): MD012, MD014,
MD075, and MD076. comparison with `14f9a91` found no new findings in the
first-group-send fix. clean the blank lines, split tables, and command
example as a documentation task.

the [markdown rules](rules/markdown.md) say since 2026-11-21 that a
reference to a file is a link, not text in backticks. AGENTS.md, README.md,
the [code map](code-map.md), and the
[plans and designs](superpowers/README.md) follow it. the other documents
do not: the [feature map](features.md) has about 250 crate-relative paths
(`client/sync.rs`), and BUGS.md, this backlog, the
[standards](standards.md), and the protocol and threat model have more. to
do: a script that turns each path that exists into a relative link, then a
check of the diff; a check in the markdown rules that finds new paths in
backticks.

## access and note follow-ups (2026-11-21)

found while the owner checked an access ask and a group join on live
devices; the defects are in [BUGS.md](../BUGS.md).

- GUI fields with no Enter subscription (checked in part 0 of stage E,
  2026-11-21): the link uses and link days of the group Info (`info.rs`,
  `link_uses`, `link_days`), the code field of the Devices window
  (`devices.rs`, `tnom:...`), and the endpoint and pin of the advanced
  first-start form (`onboarding.rs`, root `submit` only for `main`, `name`,
  `enrollment`). decide for each: Enter runs the main button of its sheet.
  test with a key event, as `enter_saves_the_group_title` does.

## colors of the chats in the GUI

owner follow-up on 2026-12-05:

- defect: the chat-list circle color cannot be changed. see the
  [live-device report](../BUGS.md#the-ios-chat-list-circle-color-cannot-be-changed).
- choose the circle color with a color picker from chat Settings.
- allow a picture to be set for the chat circle from chat Settings.
- keep the behavior across own devices and any sharing with other people
  undecided; this request does not select a synchronization policy.

these are backlog requirements, not an implementation in the current
background-notification build.

the owner asked on 2026-11-21: a person sets and picks the color of a chat
in the GUI, and the GUI has more default colors. the owner has two chats,
and both have the same color.

now: the color of an avatar comes from a hash of a stable key (the chat ID
or the member key): `color_index` in
[`avatar.rs`](../crates/im-gui/src/model/avatar.rs) takes the first byte of
SHA-256 modulo `COLORS` (8), and `HUES` in
[`theme.rs`](../crates/im-gui/src/views/theme.rs) has 8 hues. two chats get
the same color with a chance of 1 in 8; at 4 chats, the chance that two of
them share a color is above one half.

to do:

- more default colors, for example 16 to 24 hues and two lightness steps,
  each one readable with white letters in the light and the dark theme.
- iOS stores a least-used default circle color per chat. the remaining work
  here is a larger palette and support in the desktop GUI.
- add color settings to desktop GUI. iOS has app and per-chat color
  controls with a reset to the default, but the owner reports that the
  chat-list circle color cannot be changed; check that path before calling
  it complete.
- decide whether devices stage 3b should sync the local color choices to
  the own devices.
- the same rule for the colors of members in a group, if they also repeat.
- test that automatic colors differ across the first few chats. the iOS
  color storage test already covers restart and reset.

## part 0 of stage E review residuals

found in the final review of part 0 of stage E (2026-11-21).

- `mark_down` (`client/group.rs`, via `gateways::is_down`) calls each error
  that is not a `ServiceError` "down": also a TLS pin mismatch or an
  invalid reply. and a direct chat whose log the server refuses for good
  (`Expired`) gets no delete-here sheet in the GUI; the terminal has
  `/leave here`.
- the hint "The ask is in CHAT" of `/access accept` does not apply the name
  and the id filters of the command; two direct chats with one label give a
  hint that does not tell which.
- `chat_gateway` (`im-app/src/text.rs`) finds the gateway of a chat by its
  shown name; two gateways on one host with other ports have the same name.
  carry a `GatewayId` in `ChatView`.
- Enter for the Status sheet is caught before the other layers
  (`shell_keys.rs`): a sheet that opens above Status loses its Enter.
- a QR code of more than about 159 modules is wider than the sheet at the
  lower limit of 2 px; the free width does not count the 1 px border.
- `note_asks` notices only the first new ask of a snapshot (older than part
  0).
- the code text under the QR code of an invitation sheet is cut at 48 px,
  so its third line shows half (owner, live check 2026-11-21). show two
  whole lines and "…"; Copy gives the full code.

## stage E review residuals

found in the final review of the main part of stage E (2026-11-21).

- the moved-chat line shows also on a chat that the primary made or joined
  after the link, and on a third device for a chat of the phone: `maker` is
  set only on the primary (`transfer.rs`). messages sent before the
  transfer ended are absent, so the line is partly true. a flag "made after
  the link" in the offer would make it exact.
- after a good redeem of a grant, an error of
  `self.state()?.gateway(gateway)?` in `asks.rs` ends the pass before the
  grant is cleared; the next pass gets `RedeemProblem::Registered`, writes
  `AskEnd::Unusable`, and shows no access line although the access works.
  read the name with no `?`, and treat `Registered` on a grant redeem as
  success.
- the password file of `tnomd` is checked with `metadata` and read with a
  second open: a swap to a FIFO between them blocks the start. open once
  with `O_NONBLOCK`, `fstat` the handle, check, and read from it.
- the `InviteState` read right after a grant redeem goes on the shared
  mailbox connection, while the redeem used its own: a timing link between
  the new registration and the chat traffic. decide whether the threat
  model names it.

## server removal across own devices and with chats

iOS now confirms local removal of an unused server. the core rechecks that
it has no chats and no own-device setup/sync binding, keeps a usable
profile, and forgets local access, alias, preference, and cached
connection. new server management actions use the pinned fingerprint.

remaining work: removal when a server has chats, removal across own
devices, and moving the self-group log before removing its server. these
need explicit history and device-sync rules. local removal is not a ban: a
new code, voucher, or own-device transfer can introduce the server again.

## checks on GitHub Actions: later steps

the workflows of [TESTING.md](../TESTING.md#checks-on-github) run the
build, clippy, tests, the oldest Rust, markdown, secrets, and `cargo deny`.
not in them yet:

- the coverage run of TESTING.md, and a check of the stored samples of
  released versions ([release 0.1](release.md), scenarios 12 and 14).
- the packages outside the workspace (`tools/gui-stand`, `apps/ios/rust`)
  and the terminal proof (`scripts/prove_first_chat.py`, the image of
  `tests/linux/Dockerfile`).
- required checks: the ruleset `master` on GitHub (2026-12-12) blocks only
  the deletion and force pushes. when CI is green for some weeks, move to
  merges through pull requests and make the jobs of `ci.yml` required; the
  rule of AGENTS.md that the owner merges and pushes changes with it.

## CPU and memory samples of the load tool on Linux

tracked in
[GitHub issue #66](https://github.com/crazybrake/tnom/issues/66). reports,
evidence, and acceptance are maintained in the issue.

## dependency advisories of cargo deny

on 2026-12-12 `cargo deny check` (cargo-deny 0.22.3) found 9 advisories and
4 yanked versions on master. `cargo update` fixed `serde_json`, `url`,
`serde`, `pin-project-lite`, and `curve25519-dalek` 5.x. four advisories
have no fix that a `cargo update` can take; they are in `ignore` of
[`deny.toml`](../deny.toml) with the reason why they do not reach this
project now. remove each entry with the work that fixes it:

- RUSTSEC-2026-0620, `curve25519-dalek` 4.1.3 under `ed25519-dalek` 2.2 in
  `im-core`: move to `ed25519-dalek` 3 (`curve25519-dalek` 5.1). the
  signatures of chats and devices change their library: check the stored
  samples of releases and the wire tests.
- RUSTSEC-2026-0459, the SQLite of `libsqlite3-sys` 0.35: move to
  `rusqlite` 0.44 (SQLCipher 4.21, SQLite 3.54.1). SQLite is in the graph
  in one version only, so `openmls_sqlite_storage` (0.4), `refinery`
  (0.10), and arti move in the same change. a storage change: check the
  stored samples ([release 0.1](release.md), scenarios 12 and 14).
- RUSTSEC-2023-0071, `rsa` 0.9 under arti: comes with an arti that uses
  `rsa` 0.10.
- RUSTSEC-2026-0387, `crypto-bigint` 0.5 under `elliptic-curve` 0.13: comes
  with the RustCrypto crates of the next major versions (through OpenMLS,
  `hpke-rs`, and `voprf`). if a ciphersuite with P-256 or k256 is ever
  used, fix it first.

## a long notice in a terminal form is cut

tracked in
[GitHub issue #67](https://github.com/crazybrake/tnom/issues/67). reports,
evidence, and acceptance are maintained in the issue.

## devices stage 3b follow-ups

from the final review of stage 3b (2026-11-28). none blocks the devices of
the owner.

- the offer of a chat carries each alias and each check with no split. a
  group of about 1000 members with most of them set makes an offer over
  `MAX_ENVELOPE`; the seal fails and the chat does not reach a new device.
  send the lists as follow-up `data` records (the splitter of
  `own_data::snapshot`).
- no bound on a received `read`: a buggy own device that sends `u64::MAX`
  marks each later message read on each device. refuse a value far above
  the cursor of the chat.
- the first sync after mixed versions: a change on a 3b device while
  another device still runs 3a is undone when that device updates, since
  its first sync is later in the log. tell the users to update all own
  devices together, or skip the values that a received `data` record set.
- after a final refusal of a `data` record, the devices can disagree on
  that value until the next change.
- `Command::LastChat` sends the self outbox outside a sync pass: with no
  network, each chat switch can hold the worker for a network timeout.
- `send_reads` in `im-app/src/worker.rs` sits between the doc comment of
  `refresh_balances` and that function.

## devices stage 3c part 1 follow-ups

from the final review of part 1 (2026-11-28).

- the whole history of each chat stays in memory from the open of a
  profile. load the history of a chat when a view or a pass needs it, and
  drop it when no view shows the chat. a change of a chat copies only
  pointers since stage 3c part 3 (an `Arc` for each entry).
- the delete of the chunks of a chat that is gone rests on the cached state
  before the save (`cached_peek` in `State::save`); also call
  `history::forget` where a chat is removed.
- `record_delete_prefix` and `record_keys` scan the whole table; use a key
  range so that the primary key index works.
- `State::save` clones the state three times; peek through the shared
  `Arc`, and let `cached_put` take its value.
- `messages.remove(position)` (an unsent text in `delete.rs`) moves each
  later entry, so it rewrites each later chunk; rare, add a comment.
- an older state with inline history does not delete stored chunks past its
  length; harmless while no such chunks exist.

## devices stage 3c part 2 follow-ups

from the final review of part 2 (2026-11-28).

- `LogKind` in `im-wire/src/lib.rs` sits between the doc comment of
  `TokenKind` and its derive; move the comment back.
- the size flags of `tnomd` take `0B` and values under `MAX_ENVELOPE`, so a
  full part can never fit and the client retries forever; refuse them at
  start. `--objects-endpoint` is not checked; use the endpoint check of
  `tnomd`.
- no test shows that a chat log of an old database still goes after
  `IDLE_LOG` while a transfer log is not idle-swept.
- each transfer append sums all records of its log and of all transfer
  logs; a byte counter for each log in `logs` would make it cheap.
- `objects.rs` has its own `RATE_WINDOW`, the same value as `lib.rs`.
- the total of the server counts payloads only; the 1 KiB charge of a
  transfer record counts in the log, the rate, and the room of transfers,
  not in `--total-bytes`.

## devices stage 3c part 3 follow-ups

from the final review of part 3 (2026-11-30).

- `send_parts` walks the transfers by index; when one ends, the next one
  waits for the next pass. walk them by `to`.
- an ask that replaces a transfer, and "Get older messages" after a
  failure, drop the old transfer log with no delete; it stays up to 7 days
  with its chat token. delete it with the manage token that is at hand.
- the place of an upload is an entry index; a queued text that is removed
  before it makes the next entry skip.
- a queued outgoing text of the primary moves as `Queued`; the device skips
  the record later by its ID, so it shows "sending" until a receipt.
- a chat in `Waiting(OldPeer)` holds back the history of each chat, and no
  screen says why.
- `merge` builds the sets of IDs and seqs for each part; the removal of the
  moved line at the end rewrites each chunk of the chat once.
- `coming_line` sits between `event_line` and its doc comment (`names.rs`).
- the key of the parts in `upload_history` is a plain array; use
  `Zeroizing`.

## devices stage 3c part 4 follow-ups

from the final review of part 4 (2026-11-30).

- the doc comment of `HistoryAsk` sits on `Note` in `transfer.rs`.
- a note can stay "Queued" for good: after a final refusal of its event, or
  when a queued note moves with the history. mark a moved note sent, and
  let a later `note` raise the delivery of a known ID.
- two devices that write at one time show the notes in their own arrival
  order; insert by `at`.
- `noted` takes an empty text, an ID of any length, and the IDs `moved` and
  `local-*`; `delete_note` queues `note_deleted` for an unknown ID.
- a profile with one device still appends each note to the self log; a
  later device gets them by the move, so the append can wait for a link.
- the spec names the event `text` and a delete by record token; the code
  uses `note` and the note ID. align the spec.
- a test in `im-gui/src/model/chats.rs` sits above the `use` lines of its
  module; `ensure_saved` does not check `MAX_CHATS`.

## a sync pass waits one round trip for each chat

found on 2026-11-24 and 2026-11-26 on a live profile (logs of
`tnom-gui -vv` and `tnomd -vv`): each pass of `sync()` takes 1.4 to 2.3 s,
and the worker runs a pass each second on one thread. a delivery mark and a
new message wait for the pass; a sent text shows at once since `35522e5`.

the cause is the network. the server is far away: a TCP connect takes 79 to
85 ms, and each `fetch` takes the same, while the server handles it in 0.3
to 1 ms (`spent_us`). a pass sends one `fetch` for each chat, one after the
other (15 to the far server), so it waits 15 round trips. a `sample` of the
client shows 88% of a pass in `recv`. the profile also has a second gateway
on `127.0.0.1:7443` (3 more chats).

a second cost was local and is fixed on `feat/sync-state-cache`: a pass
decoded the whole client state JSON about nine times for each chat and
wrote it once for each chat (700 ms for 17 chats in a debug probe with no
network). now the vault caches the decoded state and skips a write with the
same bytes; `a_quiet_pass_decodes_and_writes_no_state`
(`im-evidence/tests/sync_cost.rs`) checks it, and the ignored
`the_time_of_a_quiet_pass` measures 158 ms (debug) and 15 ms (release) for
17 chats. the server also no longer writes on each read (`touch` once a
day).

done on `feat/sync-state-cache`: the first fetch of each chat of a gateway
goes in one batch (`fetch_ready_logs`, `Mailbox::request_many`), so a pass
waits one round trip for each gateway. a chat that has more than one page
of new records still fetches the rest one round trip at a time.

open, by effect on a far server:

1. send the appends of a flush together. today a sent text goes at once
   (`Client::push`), but each record of the outbox waits its own round
   trip, so ten texts in a row take about a second on a far server. the
   flush decides on each record by the reply of the one before it: a
   `quota` blocks the other records of its chat, a network error marks the
   gateway down, an `unauthorized` in a group waits for new tokens. a batch
   must keep these rules: send only the records that the loop would send,
   take the replies in order, and never send a record again whose reply
   came; an append is no read, so the worker must not send a batch of
   appends again after a lost reply. the test: ten texts of one chat make
   one batch, a `quota` on the third keeps the rest for the next sync, and
   no record goes twice.

1. the server tells of new records (long poll or a subscription), so no
   pass each second is needed; this needs async I/O in the client and the
   server, a stage of its own.

live check of the owner on 2026-11-27, after `520e925`: `tnom-gui` takes 1
to 5.2% CPU when idle.

measurements: `the_time_of_a_request_over_loopback` (ignored,
`im-net/tests/tls.rs`) gives about 60 us for a request on loopback, so the
TLS path itself adds nothing.

## iOS signed build cache across devices

tracked in
[GitHub issue #68](https://github.com/crazybrake/tnom/issues/68). reports,
evidence, and acceptance are maintained in the issue.

[ios-install]: ../apps/ios/install.sh

## iOS chat list recency scan

[ordered_chats][ios-recency] scans the loaded message history to sort by
the newest message in each chat. [sidebar.rs][ios-sidebar] rebuilds the
rows on a snapshot, a selection change, or a filter edit. scrolling and
ordinary renders reuse the rows. keyboard chat navigation also sorts.

a synthetic macOS Debug profile measured the median sort over 25 runs at
0.29 ms for 10,000 messages, 1.61 ms for 100,000, and 6.65 ms for 500,000.
measure on iOS if a large profile lags while filtering. cache the newest
timestamp on snapshot changes if the scan is significant.

[ios-recency]: ../crates/im-gui/src/model/chats.rs
[ios-sidebar]: ../crates/im-gui/src/views/sidebar.rs

## a running sync can delay local iOS writes

tracked in
[GitHub issue #69](https://github.com/crazybrake/tnom/issues/69). reports,
evidence, and acceptance are maintained in the issue.

## GUI command results can use another window's action context

tracked in
[GitHub issue #70](https://github.com/crazybrake/tnom/issues/70). reports,
evidence, and acceptance are maintained in the issue.

## the local name of a closed group in iOS Info

tracked in
[GitHub issue #71](https://github.com/crazybrake/tnom/issues/71). reports,
evidence, and acceptance are maintained in the issue.

## disposable GUI stand uses old invitation API

tracked in
[GitHub issue #72](https://github.com/crazybrake/tnom/issues/72). reports,
evidence, and acceptance are maintained in the issue.

## align rustls versions and migrate the shared TLS provider

the owner confirmed these warnings in an iPhone build on 2026-12-24. the
current locked dependency graphs select rustls 0.23.46 in the workspace and
0.23.49 in the separate iOS package. five production calls in
[the TLS adapter](../crates/im-net/src/tls.rs) use
`ring::default_provider`. rustls
[deprecated that provider in 0.23.48][rustls-ring-deprecation] because it
has no post-quantum key exchange; this is not a renamed API.

owner decision on 2026-12-24: defer this shared project task until after
merging the current iOS branch. it is not part of the current iOS work.
then align the compatible rustls versions in the workspace and standalone
iOS package and migrate the explicitly selected shared TLS provider to
`aws-lc-rs`. use the current supported patch version when implementation
starts, rather than treating today's 0.23.49 as a permanent pin. do not
downgrade rustls or suppress the warnings as a substitute for that choice.
a provider migration needs shared client/server interoperability,
certificate-pin and handshake-signature rejection, TLS 1.2 refusal, Tor
transport, and iOS device/simulator build checks. the current UI work does
not change the provider. no TLS failure was established by this warning.

## links and references

- [project](../PROJECT.md), open question 3
- [threat model](threat-model.md)
- [protocol](protocol.md)
- [RFC 9474: RSA blind signatures][rfc9474]
- [RFC 9497: oblivious pseudorandom functions][rfc9497]
- [RFC 9578: Privacy Pass issuance protocols][rfc9578]
- [Apple: notification documentation][apns-docs]
- [Apple: developer membership][apple-membership]

[rfc9474]: https://www.rfc-editor.org/rfc/rfc9474
[rfc9497]: https://www.rfc-editor.org/rfc/rfc9497
[rfc9578]: https://www.rfc-editor.org/rfc/rfc9578
[apns-docs]: https://developer.apple.com/documentation/usernotifications
[apple-membership]: https://developer.apple.com/programs/whats-included/

## async I/O part 1 review residuals

found in the final review of `feat/async-io` on 2026-12-02; not fixed in
part 1:

- a frame header makes the server allocate the whole body (up to 256 KiB)
  before the body comes: 10 000 connections that send only a header take
  about 2.5 GiB until the idle timeout. read the body in parts. measure in
  the load tests.
- `tnomd` does not check the limit of open files (RLIMIT_NOFILE) at start
  against `--max-connections`; an accept that fails pauses 100 ms.
- the watcher backs off only when a pass answers in under a second
  (`QUICK`); the check that the list did not change is enough.
- a stop of a watcher can wait its pause (up to 60 s) plus one `watch`.
- `watch` answers `changed` for a gone log before it checks the token: a
  caller can learn that a log ID is gone (IDs are random 32 bytes).
- logs after the first 1024 of one gateway sync only at the heartbeat.
- one revoked read token fails the whole `watch`; the gateway then polls
  each second and tries a new watcher after each pause.
- the test fixture (`Direct`) does not answer the first `watch` of a
  connection at once, as `tnomd` does.

## reactions to messages

request of 2026-12-10: a person adds a reaction (an emoji) to a message;
each member sees the reactions under the message, with who added each.

open points:

- the wire form: a reaction is a small record in the chat log that names
  the target message (as a reply and a deletion do, see "reply to a
  message"); a second record removes it. a reaction to a deleted or unknown
  message is dropped.
- the set: any emoji, or a short fixed list; one or more reactions of one
  person on one message.
- no notice and no unread mark for a reaction, or only for a reaction to an
  own message.
- the chat list shows the last message, not a reaction.
- the cost: each reaction is one record in the log (the rate of a log, the
  quotas of the server).
- all clients: the terminal (a command and a line under the message), the
  GUI, and iOS. an older client ignores the record with no damage (a named
  feature in `hello`).

## delete a message on this side only

request of 2026-12-10: delete a message only for oneself; the other members
keep it. today Delete removes a message for all members
(`Client::delete_message`, `client/delete.rs`), and only the own messages
or the messages a manager can remove. a delete on this side can remove any
message, also a message of a peer.

open points:

- this device only, or each own device (a record in the self log, as the
  data of stage 3b); the second is what a person expects.
- the history moved to a new device (stage 3c) must not bring the message
  back.
- `Client::delete_here_entry` (`client/history.rs`) erases one entry on
  this device; today only the tests call it.
- the menu of a message gives two actions: "Delete for me" and "Delete for
  all" (the second only where it is allowed).

## messages that disappear

found on 2026-12-16: a chat has no timer for its messages. a text stays in
the history of each device until a person deletes it, and on the server
until its storage limit removes it.

idea: a member with the right sets a time for a chat (for example 1 hour, 1
day, 1 week). each new text carries its end inside the encrypted content,
so the server does not see it. each device erases the text at its end, also
in the history that moves to a new own device and in the search.

open points: the server keeps the ciphertext until its storage limit; an
end in the clear metadata lets it erase the text on time, but shows the
setting of the chat to the server; who may set the time (a right of the
group, as for the title); the clock of each device, and a text that arrives
after its end; the drafts, the saved messages, and the copies in the
history move of stage 3c; how the chat shows the time and its changes; the
limit for the user documents: a changed client or a screenshot keeps the
text, as for a deletion.

## edit the message list in the GUI

request of 2026-12-10 (also item 5 of "messages and keys in the GUI", and
the iOS request in "iOS chat menu opens message-list editing and chat
clearing"):

- a mode of selection in the feed: mark several messages, then delete them
  in one step. Delete for all is on only when each marked message allows
  it; else only "Delete for me" (see "delete a message on this side only").
- clear a chat: remove all messages of a chat; the chat itself stays. this
  is a delete on this side only (each own device); a clear for all members
  is not wanted (it needs the right to delete each message of the peers).
- the terminal client: a command to clear a chat, if it costs little.

## a profile that came to another phone as a copy

the iOS client keeps the profile out of the iCloud and Finder backups
(`NSURLIsExcludedFromBackupKey`, `apps/ios/native/Background.m`), so a
phone restored from such a backup starts with no profile. not known:
whether the direct move from iPhone to iPhone copies the directory. if it
does, two phones have the same leaf key and disturb each other in each
group.

- check the direct move with a disposable profile.
- if the profile comes with it: keep a random mark in the Keychain (this
  device only) and in the vault. when the mark of the Keychain is missing
  or differs, do not connect; tell the person to link this phone as a new
  device or to restore the history from a backup.

## a backup of a profile and its restore

both parts are implemented on `feat/backup-1`, not merged, live checks
open: a recovery key and an archive file with the history, and the return
of the person into the chats ([usage](usage.md#backup-and-restore)). the
[design](superpowers/specs/2026-12-25-profile-backup-design.md) and its two
parts are the current text and replace the points below where they differ.

open design points, found while building part 2 (2026-12-27):

- a new own device waits with no end for a chat in which an old member
  never updates, though a device link of version 1 would work there. its
  key package ends after about 3 months, and then the transfer of this chat
  is over for good. decide: offer a link of version 1 after some time, or
  say in the chat for whom it waits.
- an open transfer of a chat that the primary lost for good, with no return
  possible, waits with no end, and it holds the automatic send of the
  history to the new device. decide how the transfer and the arrival on the
  other side end.
- a return box on the server for each person and chat: it would bring back
  a reader, and a person whose tokens changed after the last file. it
  changes the wire, the server, and its limits. do it only if this happens
  often.
- a member that can only read, or a second device of a member, with an old
  client loses the chat at a return with no warning, and needs a new
  invitation. a check of each leaf before the commit cannot replace it: a
  reader cannot commit the update of its leaf, so such a check would hold
  the group with no end. decide: a line in the chat for these members, or a
  notice in the old client.
- a group in which all others can only read gives no return. decide: a hint
  to the only writer to make a second one, or the return box above.
- the copy of a group that is live and has no proof yet has the write token
  of the member that made the welcome. in a false group this token can be
  false too. decide whether the copy keeps the token of before until the
  proof.
- a chat that only the copy has (`State.kept`): the members that the
  archive knew (`Kept.known`) are not in the next copy, so a later restore
  has a weaker proof for this group.
- the limit of a copy is 128 chats, with no limit on its servers. say in
  the backup page when a chat has no place, and set a limit for servers.
- when another own device writes the first file with a new recovery key, no
  device says "Destroy the old files and the old words". decide: tell it by
  the self event `backup_made`.
- no limit on the returns of one person: a thief with the root key and the
  write token can make one about each 10 seconds
  ([threat model](threat-model.md#a-thief-and-the-return-of-a-person)).

what the archive holds and what a restore gives:

- the history of each chat (texts, names, verified marks, saved messages):
  a restore shows it again, read-only at first.
- the MLS state cannot come back as it was: the groups went on to later
  epochs, and old keys must not open new messages (forward secrecy). so a
  restored profile joins each chat again as a new device: through an own
  device that still works (the link of stage 3a), or by a new invitation of
  a peer when no own device is left.
- the server access (tokens, rights) of the archive can be spent or gone by
  then; the restore needs a voucher or an invitation again.

decisions of 2026-12-10:

- the key of the archive is symmetric only (as the vault: XChaCha20-
  Poly1305, a key of 256 bits). it comes from a generated recovery key (for
  example 24 words or a QR code), not from a password that a person chose:
  a stolen archive gives an attacker unlimited offline tries, and a
  generated key leaves nothing to try. no public key wraps the key of the
  archive: a quantum computer breaks X25519 and RSA, but not a symmetric
  key of 256 bits. the recovery key of scenario B of the multi-device
  design can be the same key.
- the archive holds no identity key. a restored profile is a new device or,
  with no own device left, a new identity that the peers verify again. so a
  decrypted archive gives the history, but not the power to act as the
  person.
- the client tells the person that a message deleted later (also "delete
  for me") stays in each archive made before; an archive in a cloud lives
  for years.
- the threats of the archive go into the threat model: offline tries, old
  copies, metadata (the size and the date of the archive tell how much the
  person writes).

the hard points:

- the form of the archive must outlive versions of the client (as the rule
  of release 0.1 for profiles and the server data).
- where the archive lives (a file the person keeps, a cloud of the person,
  a server of the person) and how often it is made.

## post-quantum key exchange in MLS

found on 2026-12-10: the chats use the MLS suite
`MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519`
(`crates/im-core/src/chat_crypto/mod.rs`). an attacker that records the
traffic or the server logs now can read them later with a quantum computer
("harvest now, decrypt later"): X25519 is not post-quantum. a hybrid suite
(X25519 with ML-KEM) closes it for the content; Ed25519 signatures matter
only while they are checked, so they can wait.

open points: the support of hybrid suites in openmls; the size of key
packages and welcomes (the limits `MAX_ANSWER` and `MAX_ENVELOPE`, see
"load test findings"); a change of the suite of an existing group (a new
group, or a move).

## padding of chat messages

found on 2026-12-16: no group config of `im-core` sets `padding_size`
(`MlsGroupCreateConfig::builder` and `MlsGroupJoinConfig::builder` in
`crates/im-core/src/chat_crypto/mod.rs`), so openmls adds no padding. the
size of a ciphertext follows the size of its text. the server, also an
onion server, sees which record is a short reply, which is a long text, and
which is a service record (a read marker, a name, a verified mark), and can
guess the kind of each record by its size.

idea: set `padding_size` (for example 256 bytes) in each create config and
each join config. the padding is a choice of the sender, so the protocol
and the other clients do not change.

open points: the size of the step against the cost in storage and traffic;
existing groups keep their stored config, so they need a change of it (for
example `MlsGroup::set_configuration`) at load; the limit `MAX_ENVELOPE`;
the welcomes, the commits, and the self records, which also show their
sizes; a test that two texts of different size give one ciphertext size.

## a key update on a timer

found on 2026-12-16: a member device makes a commit that changes its own
leaf key (`force_self_update`) only for a change of the leaf parameters
(`crates/im-core/src/chat_crypto/group.rs`,
`crates/im-core/src/chat_crypto/mod.rs`) and for `rekey_leaf`. there is no
update on a timer. MLS gives post-compromise security only through such
updates: an attacker that copied the leaf secrets of a device once can read
the new messages of the chat until that device makes its next commit with a
new leaf key, which can be months later. a removal of the device stops it,
but a device that the person does not know as stolen stays in the chat.

idea: each device makes an update commit in each chat where it is active,
after a time (for example 7 days) or after a number of messages since its
last own leaf change. a commit of the device for another reason that
changes its leaf resets the timer.

open points: the period and the number of messages; the cost in commits for
large groups (300 members) and for many chats of one person; the rights:
may a reader that cannot send update its leaf, and how do the rules of the
group check such a commit; races with other commits and with proposals that
wait (a rekey is refused while proposals wait); offline devices, which
update at their next sync; the threat model (s3, a lost or stolen own
device) and the protocol text.

## device events in each chat

a link of a new device writes "you have a new device" into each chat of the
person, and "X has a new device" into each chat of the peers
(`GroupEvent::Device`, `crates/im-core/src/client/names.rs`). the chat list
shows the last record, events too (`preview` in
`crates/im-gui/src/model/chats.rs`), so after a link each chat shows the
event and not its last message (seen on the iPhone on 2026-12-03).

the events give the peers almost nothing: a device comes into a chat only
by a signed link of an own device of the same person (`DeviceLink`), so the
server cannot add one; a peer has no way to check a new device, and many
equal events teach people to skip events. the case that matters is a device
linked by someone who held the unlocked phone: the person must learn it, on
the own devices.

proposal:

- no device events (new or removed, own or of a peer) in the chats.
- one notice on each own device of the person: "Linked a new device: NAME,
  TIME", with a way to Devices, where it can be removed. the place of the
  notice: see "a service chat for the notices of the profile" below.
- the number of devices of a member in the chat Info, if wanted, not in the
  feed.
- the list line of a chat: the last message, not an event, unless the chat
  has no message (GUI, iOS, terminal).
- the events already in the history: hide them in the view, or keep them.

## a service chat for the notices of the profile

wish (2026-12-26): a link of a device and a restore from a backup must
leave a record that the person finds later, as the login messages of
Telegram do. the first idea was to write it into Saved messages.

proposal: a separate chat with the name "tnom", only to read, one for each
profile.

- the client of each own device writes the records, from the signed events
  of the self group. the server writes nothing: it does not know the
  devices of a person, and a text of a server in this chat would be a way
  to deceive the person (a false "your account is blocked"). a notice about
  a server names the server, and it is a text of the client too.
- not Saved messages: there the person writes, so a record among the notes
  is easy to miss, and a note can look like a record.
- records: a device was linked, a device was removed, a device became the
  primary, a new recovery key was made. each has the name of the device and
  the time, and a way to Devices.
- a restore goes with no server first, so the other devices learn of it
  only when the restored profile comes back into a chat
  (`State.replaced_at`), and a restore of a file with no keys is never
  seen. the chat must not promise more than this.
- it replaces the device events in each chat (the section above).
- the chat shows in the list only when it has a record; an important record
  counts as unread.

open points: which records make a notification; whether the record is a new
self event or each device writes it from the events that it reads; a device
that was offline for longer than the self log keeps its records; clear of
the chat.

related: Saved messages is one chat for the profile, not one for each
server. its notes go through the server of the self group, and no screen
says which one. show it in the Info of Saved messages (item 10 of the iOS
review of 2026-12-16).

## a reminder for each chat that comes back later

found by the review of 2026-12-27. after a restore the client asks for a
new backup until the first file is written. a chat that comes back after
this file, or a group that changes its tokens later, has the old tokens in
it. with no folder (always on the iPhone) only the weekly reminder follows,
so a second loss in that time needs a new invitation to such a chat.

- idea: show the reminder again when a chat came back, or changed its
  tokens, after the last file.
- a file that was started before the first return and confirmed after it
  also ends the reminder. store the time of the first return and compare it
  with the time of the file.

## device removal residuals

found while building the removal of a device (2026-12-04):

- a device that removed the primary gets the roots with the words of the
  recovery key (`take_roots`). a chat that only the lost primary had stays
  in the copies (`State.kept`), but only a restore of a later file comes
  back into it. this device could make a return (`State.returning`) for
  such a chat itself, but it must not come back into a chat that the person
  left.
- until the words are typed there, the copy in the files of the new primary
  has the tokens of before the removal. the removal changes the tokens of
  most chats, so a restore of such a file needs a new invitation for these
  chats.
- a replaced old device (`State.replaced_at`) goes on with its backups. its
  newer files do not have the keys of the chats into which the person came
  back on the new device, and nothing says so on the old one. open: stop
  the backups there, or show it at the file; and whether `keep last two`
  may then delete the last good file. such a device can also offer a new
  recovery key, and after the first file with it say "Destroy the old files
  and the old words", though the older files are the better ones. so it
  must make no such offer.
- a removed device keeps its own server registration; the server cannot
  tell it from others (anonymous tokens).
- a removed device of a member with write but no manage keeps the write
  token of a group until an owner device rotates.
- after a lost commit, `queue_access` runs while `own.removing` still holds
  the device; if the removal is then abandoned after a rotation, a staying
  device may miss its access record (nothing queues it again): queue the
  access records again. fix before the release.
- a group device add refused with `Unauthorized` is final
  (`drop_refused_add`): after a rotation of the group, a new device of a
  member can lose the group (a direct chat waits for the token). fix soon.
- the outbox at `MAX_OUTBOX` skips an access or `direct_access` record with
  no trace, and nothing queues it again: the peer waits for ever.
- `sync_group` appends before it reads the log: a member with an old write
  token may not read the access record in that pass.
- no test of two creator devices that race to rotate a direct chat.
- in a direct chat, any `Unauthorized` makes a text or a device add wait
  with no end and no problem shown, also when no token comes (for example a
  removed creator device that rotated first, or a really wrong token): cap
  the wait by tries or age for texts and device adds, then show a problem.
- a device added in the gap between a read of a rotation and the record of
  the new tokens can get the old write token from the transfer of its
  primary and wait for ever (a group and a direct chat).
- the self group check does not constrain the order of the device list or
  the fields of a new entry.
- caps per leaf (a feature is on only when each leaf of each person named
  it), or send the `direct_access` record again to a leaf whose append is
  refused.
- `lost_leaf` counts leaves per person: one commit that removes and adds a
  device of the same person gives no rotation (no such commit today).

## device removal residuals, stage 2 follow-ups

found while building the rotation of the self log tokens and the return to
a chat (2026-12-04):

- a self log that a removed (stolen) device took first (it rotated the self
  log tokens before the person removed it) needs a new self log; today the
  other devices only see their appends refused.
- after another device rotated the self log tokens, a link commit sent with
  the old write token is refused once and dropped, and a link welcome in
  the same window is lost: the link times out.
- no binding from `SelfApp::Root`: a chat that an own device made and did
  not yet tell in `Leaves` can still be lost by a removal; the return
  covers it when the primary holds the root.
- `bound` takes any gid and leaf from an own device with no limit on the
  number of bindings.
- a primary that a removal took from a chat (a remover that is not the
  primary swept a leaf that the primary had not told in `Leaves` yet, after
  a rekey of the leaf or a new chat) gets no return: the chat says to leave
  it and ask a member for a new add (`LOST_PRIMARY_TEXT`). the better fix:
  the primary adds itself again by a transfer from another own device, or
  re-joins with its own root.
- a lost chat marks each waiting text failed, also a text whose append was
  sent with no reply (`attempted`), which can be in the log.
- a failed join at a return leaves the chat lost for good, with a phantom
  leaf of the device in the group; the person can only leave the chat.
- a leave of a lost chat while a return is in flight can leave an orphan
  arrival on the device.
- messages sent in a chat between the loss and the return cannot be read by
  the returned device (MLS joins at the new epoch): a known limit; the
  history move of stage 3c could fill it later.

- a `Sealed::Bad` or an oversize record still drops an own `Tokens` record.
- a permanent final refusal of an own `Tokens` record blocks the self
  outbox (the self log notice shows).
- a pending add commit to a device that was removed can still land and give
  it a phantom leaf (no welcome goes).

## Devices only in the app menu of the GUI

the owner found (2026-12-05): `tnom-gui` opens Devices only from the macOS
app menu ("Devices…", `crates/im-gui/src/platform/macos.rs`), not from a
place inside the window. a person looks for the own devices in the window
(next to the profile, the Status sheet, or the chat list menu) and does not
find them; the removal of a lost device, which is urgent, is hidden there
too. proposal: an entry to Devices inside the window (for example in the
profile or Status area, and in the "+" menu), and keep the app menu item.

## a send can show as failed while it is queued

tracked in
[GitHub issue #73](https://github.com/crazybrake/tnom/issues/73). reports,
evidence, and acceptance are maintained in the issue.

## load test findings

found by the load tests of 2026-12-05 ([load.md](load.md)); each item has
its numbers there.

- server latency under load: with 1000 watching connections, 50 appends a
  second have a p99 of 147 ms, and 100 a second a p99 of 20.6 s while the
  server still completes 99.4 a second; 8 append connections instead of 256
  gave a much lower p99 at 200 a second. so the time is probably a wait in
  the queue for the one lock. with 100 real people at 5.4 texts a second
  `tnomd` used a mean of 0.7 core, with peaks at one core. measure the time
  in the lock and in the queue first; then check and fix in this order: the
  one lock of `QueueService`; `stored_total()`, a full scan of `records`
  and `join_requests` on each append and quota check (keep a running total
  or a table of sizes); the work of each append for each waiting `watch`
  and the fetches that follow; one fsync for each append.
- a long request (a full read of a large log, the write of `stats.json`)
  probably holds the lock and delays the other requests under load. run 2
  did not show it: its long step at 1000 connections ran on a saturated
  server. measure it at a rate that the server holds.
- a group that grows fast reaches the rate of its log (300 records a
  minute), because each join makes records of each member (caps, keys).
- the measure of a server restart in `tnom-load` (`server_recovery`) waits
  for the first text to each client, and people send each 10 to 30 s, so it
  gives about 40 s for a reconnect of about a second. measure the time to
  the first `watch` or fetch of each client after the restart.
- a server with no `transfer-v1` cannot take the tree of a large group: the
  add merges, and the welcome is dropped with `GroupTooLarge` on the
  committer; the joiner waits until its answer expires. check the feature
  before the commit (it needs the features of the gateway in the state).
- a profile of 100 chats with 10 000 texts each takes about 1 GiB of memory
  and 2 s to open (the history in the state record).
- the median time from a send to a receipt is 0.76 s on one machine; the
  append median at low rates is 3 to 7 ms. measure where the time goes: the
  `watch` and fetch path, or the client.
- run 2 needs a warm-up step: its first step comes right after all the
  `watch` requests, and with 10 000 connections it was the only step that
  was over (p99 1.9 s; the next step at the same rate had 85 ms). until
  then the first step of a run is not a capacity number.
- run 1: only 1 of the 5 client kills "at a send" came while the send was
  in the worker (a "sent" line in the 200 ms before the kill). put the kill
  after the "sent" line of the client, not after the planned time.

- an add of a new own device into a group waits (`OldPeer`) until each
  member of the group names its features again on a pass of its own: a new
  member cannot read the caps records from before its join. one member who
  is offline for long holds the device adds of each new member (seen in
  `welcome_sizes` with `MEASURE_DEVICES`, 2026-12-10). the members could
  name their features again when they see an add, or the committer could
  put them in the welcome.
- a commit grows about 93 bytes for each leaf of the group, not with the
  log of the leaf count: the adds probably blank the paths of the tree, so
  a commit encrypts to many single leaves. updates of the paths (an own
  update commit now and then) could keep it small.

### load tests: not measured yet

- the peak memory of `tnomd` with concurrent fetches of records of the
  largest size.
- 100 000 logs, and one full log of 64 MiB.
- what a client sees past the connection limit of the server.
- the retention sweep under load.
- the hash chains of the members of a group agree after the run (no public
  API to read them).
- 1000 or 10 000 real clients with crashes.
- the limit of the server with 10 000 connections (the run stopped at its
  first step).

## native participant hardware Escape needs a live keyboard check

found on 2026-12-10 while testing the UIKit participant screen. XCTest
`typeKey:XCUIKeyboardKeyEscape` did not navigate from the alias field in
the software-keyboard simulator session. temporary event tracing showed no
`UIPress` or custom command eligibility callback in the field; the field
retained keyboard focus. Return and touch/swipe navigation pass. the
hardware-Escape UI tests (participant and personal invitation) skip
software-keyboard sessions and remain a live check with a physical
keyboard. UIKit Escape commands retain native editing shortcuts; do not
treat a simulated Escape as verified hardware input until the responder
receives it. the cause of the injection failure is not established.

## faint input text outside an iOS form

tracked in
[GitHub issue #74](https://github.com/crazybrake/tnom/issues/74). reports,
evidence, and acceptance are maintained in the issue.

## desktop server alias editing

the local alias store and the iOS server selector editor are implemented.
desktop selectors and status rows can show aliases; a native desktop or
shared settings editor is still needed. aliases must remain separate from
routing identity and keep the endpoint available.

## Tor state on disk

Arti caches the bridges in use in `<profile>.tor/` (not encrypted): an own
obfs4 or webtunnel line (address and `cert=`) is readable there, also after
`/tor no-bridges` (final review of `feat/tor`). now an accepted exposure in
the threat model, n1. a fix: keep the cache of own lines in a folder that
the worker removes at a change of the bridges and at lock, or keep the Arti
state in memory only for the mode `Lines`.

## Tor follow-ups

found in the final review of `feat/tor`:

- each unlock retry restarts Tor, also with the same bridges, and stops a
  bootstrap that still runs; a setup that fails for `TorNotReady` says
  "Could not connect securely" and not "Waiting for Tor".
  (`im-app/src/tor.rs` `open`, `worker.rs` `failure_of`)
- a failed setup leaves Tor and a bridge program running until the next
  unlock or lock.
- `/tor bridge` checks only the first word; a line that Arti cannot read is
  saved, and each start of Tor fails until the bridges change. parse it
  with Arti at entry.
- `ArtiDialer::new` builds its runtime before the check of the bridge
  programs, and the check does not look at the executable bit.
- `choose` restarts Tor with no change (`/tor no-bridges` while off); two
  quick `/tor bridge` before `Event::Bridges` lose the first line.
- `tnomd` checks the shape of a v3 onion name, not its checksum: a typo
  gives codes that each client refuses.
- a client does not use the `objects` reply yet; when it does, it must
  refuse a direct objects endpoint of an onion server (a hostile server can
  send one).
- the Docker files of `deploy/tor` are not run yet (`docker compose config`
  passed).


## iOS embedded Tor transport lifecycle

found while integrating IPtProxy 5.10.0 for iOS on 2026-12-11:

- IPtProxy registers transport implementations globally. a second
  Controller fails even after stopping the first one's listeners. use one
  controller for the current single iOS profile path. a future parallel
  profile design must provide separate transport state without creating
  another controller or sharing caches between profiles.
- IPtProxy Stop closes listeners and active copy loops. a transport dial
  already inside the upstream Dial function does not observe that stop
  until Dial returns. Arti's runtime and streams still stop. investigate
  upstream cancellation for this residual rendezvous work before claiming
  that every transport task ends immediately at profile lock.

## logs of one person that a server cannot link

found in a review of the threat model after the merge of `feat/tor`
(2026-12-11); threat model i3, a4, n1.

a server, also an onion server, learns which logs one person reads:

- one `watch` of a client names each log of the profile on that server
  (each chat, each log that waits for a join, the self log); see
  [architecture](architecture.md), the watchers.
- one sync pass (`Client::sync`) reads the logs of a server one after the
  other, at one time, at each pass.
- on an onion server, each connection of a profile to one server goes on
  one Tor circuit: the isolation is `host:port`
  ([`tls.rs`](../crates/im-net/src/tls.rs), `connect_cancellable`). the
  operator sees this through the `tor` of the server.

so the operator can make the graph of the chats of a person, and link it to
the voucher that it gave to that person. a Tor isolation for each request
alone gives nothing: the first two links stay. a real fix changes the
protocol: a `watch` for each log (or for small random sets), each on its
own circuit; reads at random times; maybe cover traffic; and the separate
connections of a4. the cost: many more connections and Tor circuits
(seconds each), against the load fix of one `watch` for each server, see
[load](load.md).

first decide if a server must not link the logs of a person: in 0.1 the
operator is the owner and the people are friends, so the threat is small.
it grows when people use a server of an operator that they do not trust.

## a moving sign of "connecting" in tnom-gui

owner request on 2026-12-11: the word "connecting" in `tnom-gui` stands
still, so a person cannot tell a slow connection (Tor, Snowflake) from a
stuck one. add a small turning circle next to the word, or dots that run at
its end ("connecting", "connecting.", "connecting..", ...). places: the
connection indicator of the sidebar
([`sidebar.rs`](../crates/im-gui/src/views/sidebar.rs), `"connecting"`),
the chat header ([`header.rs`](../crates/im-gui/src/model/header.rs),
`Connecting`), and the info panel
([`info.rs`](../crates/im-gui/src/views/info.rs)). the motion stops with
the reduced motion setting of macOS.

## own names of servers in tnom-gui

owner request on 2026-12-11: a person cannot remember an onion address (56
letters) and cannot tell two servers apart by it. let a person give each
server an own name, for example "home" or "work", and show it where the GUI
shows a server (the server of a chat, the gateways, the Tor section); the
address stays one click away, for a check.

- the name is own data: it goes to each own device in the self group, as
  the aliases of members do
  ([`own_data.rs`](../crates/im-core/src/client/own_data.rs)); no server
  and no other member reads it.
- a server with no name shows a short form of its address, not the whole
  address.
- the terminal client gets the same, for example a command `/server name`;
  the iOS client later.

local iOS aliases are now implemented and keyed by the pinned TLS
fingerprint. they remain device-local. this backlog item requests a
separate extension: synchronized own names on the other clients and across
own devices. retain the existing local aliases during that work.

## a burst of sync passes while Tor fails at once

tracked in
[GitHub issue #75](https://github.com/crazybrake/tnom/issues/75). reports,
evidence, and acceptance are maintained in the issue.

## real-server contact-code wait

tracked in
[GitHub issue #76](https://github.com/crazybrake/tnom/issues/76). reports,
evidence, and acceptance are maintained in the issue.

## Settings of tnom-gui in the form of macOS

owner request on 2026-12-11: the app menu item "Devices…" becomes
"Settings…" (⌘,), and its window follows the rules of a macOS settings
window, not a sheet with mixed parts. now one Devices window holds the own
devices, the name of this device, the code warning switch, and the Tor
section.

proposed form (Apple Human Interface Guidelines, "Settings"): a window of
its own with a toolbar of panes, each with an icon and a name, for example
General (code warning, Touch ID), Devices (own devices, link, remove, the
name of this device), and Network (Tor: state, bridges); the title of the
window is the name of the open pane; a fixed width; a change applies at
once, with no Save button; the window opens on the last pane. the iOS
client keeps its own settings screen.


## desktop and terminal transfer destination labels

native iOS Settings now uses the destination leaf and computed transfer
progress. the shared `TransferView` retains these fields without changing
the stored or wire form. the desktop Devices view and terminal screen still
show the older coarse transfer text. use the destination and step in those
presentations too, without combining equal names or promising that a
pending transfer finishes soon. this is outside the native iOS stage.

[rustls-ring-deprecation]: https://github.com/rustls/rustls/releases/tag/v%2F0.23.48
