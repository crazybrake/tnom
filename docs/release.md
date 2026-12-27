# release 0.1

## status

approved by the owner on 2026-11-21, after the product audit of the same
day. update the marks of a scenario when a test or a live check changes
them; a change of the scope needs the owner.

this file tells what release 0.1 needs, what works, and what blocks it. the
work itself goes through the [plans](superpowers/README.md), the
[backlog](backlog.md), and the
[defects](https://github.com/crazybrake/tnom/issues); this file only points
to them. GitHub Issues holds all bug reports and acceptance; BUGS.md is a
migration link index. this is not a second list of tasks.

the iOS integration `72c2d10` was checked on 2026-12-11 with the full
workspace: 2255 passed, 16 ignored. it changes shared server selection and
Tor paths used by scenarios 3, 5, 11, and 15. iOS builds and native tests
do not change the terminal or macOS live marks. the iOS client is in the
scope since 2026-12-13; the scenarios do not have iOS marks yet.

the native iOS Servers follow-up changes the connection presentation of
scenarios 11 and 15: Connection lists subtitle statuses and opens one
server's details with Reconnect progress and its retained outcome. onion
server details include a Snowflake switch and bridge input on the same
page. native iOS keeps Snowflake off when the person turns it off. the
header connection label opens Connection directly. it also reuses local
server names. this adds no release scope and grants no live mark; owner
phone acceptance is pending. the 2026-12-24 working-tree fixes passed
focused worker/session/adapter/Tor checks, 25 native contracts and an
actual-app Reconnect UI check on iOS 26.4, and five contract plus two UI
checks on iOS 17.5. these checks add no live-device acceptance mark.

the 2026-12-24 Send follow-up changes the iOS message-entry control to a
system button. eight native contracts and two UI checks pass on iOS 17.5
and 26.4. an actual-app local-peer check confirms one exact delivery and
keyboard retention. this adds no release scope or live-device mark. the
owner accepted it on 2026-12-25
([issue #77](https://github.com/crazybrake/tnom/issues/77)).

the 2026-12-24 chat-list search follow-up separates inactive reveal from
active header search. the owner clarified that the inactive row must be
part of the scrolling list. it is now the hidden first list item; revealing
it does not resize the viewport, and it scrolls away with chats. native
header/search checks pass on iOS 17.5 and 26.4; an actual-app
swipe/tap/close check passes on iOS 26.4. this changes the iOS interaction
only, adds no release scope, and grants no live mark. the owner accepted it
on 2026-12-25 ([issue #78](https://github.com/crazybrake/tnom/issues/78)).

the 2026-12-24 own group-name reset fix addresses an existing group-name
scenario. a linked-device regression reproduced an old name returning after
clear. revisioned names and explicit removal now order edits across
devices; transfer and own commits preserve them. this changes no release
scope and grants no live mark. deployed clients still read nonempty names.
an old receiver needs a reader update for removal across stale copies; own
writers need current builds for consistent ordering. the owner confirmed on
2026-12-25 that old TUI and old GUI still show a name after clearing; the
old GUI restores the first name that was set. the owner then confirmed that
clearing works with both new GUI and new TUI receivers;
[issue #9](https://github.com/crazybrake/tnom/issues/9) records that
acceptance. older receiver binaries still require an update. this does not
grant a live pass to the whole group scenario.

## scope

the owner decided on 2026-11-21:

- users: the owner and a few friends, on the server of the owner.
- clients: the terminal client `tnom`, the macOS client `tnom-gui`, and the
  iOS client (2026-12-13). the iOS client is not published in the App
  Store.
- stages: gateways E, devices 3b, devices 3c, async I/O part 1 (the server
  on tokio, `watch`), the residuals of device removal, and the load tests
  are in 0.1. the load tests of 0.1 are 100 real clients with crashes and
  the capacity of the server with 1000 and 10 000 connections of a protocol
  driver (2026-12-05, [load.md](load.md)); a run of 1000 or more real
  clients comes after 0.1. an async client core (async I/O part 2) is out
  of 0.1 (2026-12-05): the clients keep a synchronous core on a worker
  thread, and the screen never waits ([coding style](rules/code.md), "waits
  and locks").
- name: the product is `tnom`, "Trust No One Messenger" (2026-11-24). the
  executables are `tnom`, `tnom-gui`, and `tnomd`, and each code starts
  with `tnom:`.
- data: from the release of 0.1, each new version of the client and of the
  server keeps the data of the version before it: the profiles, the chats,
  and the server database. a new database or a new profile is not a way to
  update.
- versions: a new server works with each older client of 0.1.x. an old
  client keeps its features and does not get the new ones; a person who
  needs a new feature updates the client. the server tells its features in
  `hello`, and a feature that the client does not know gives `upgrade` only
  for that feature. clients of two or three versions in one chat are
  normal: a record of a newer kind shows in an older client as a line that
  asks for an update, and the chat goes on.
- Tor (2026-12-10): `tnom` and `tnom-gui` reach a server with a `.onion`
  address through Tor built into the client (Arti), with optional bridges
  (Snowflake, obfs4, webtunnel). the address decides the path: an onion
  address only through Tor, any other address only directly. the server
  runs behind a standard `tor` program. an async client core stays out.
- backup (2026-12-25): a backup of a profile and its restore as a new
  device of the same person are in 0.1
  ([design](superpowers/specs/2026-12-25-profile-backup-design.md)). both
  parts are implemented on `feat/backup-1` in all three clients, not
  merged, live checks open: a recovery key, an archive file, and the old
  history (part 1), and the return into the chats (part 2).

out of 0.1: "remove this device and sign out" ([backlog](backlog.md)), the
iOS client in the App Store, servers of other operators as a main path,
public users.

## how a scenario is ready

a closed task does not make a scenario ready. each scenario has two marks:

- auto: an end-to-end test goes through the full scenario. for the core, a
  test in [`crates/im-evidence/tests/`](../crates/im-evidence/tests/); for
  the terminal, a check of
  [`scripts/prove_first_chat.py`](../scripts/prove_first_chat.py); for the
  GUI, a view test or a run of the
  [GUI stand](../tools/gui-stand/README.md).
- live: the owner did the scenario on real devices. the mark names the
  date, the commit, and the client.

a scenario is ready when both marks are there for the current commit of the
release, and no open
[GitHub issue](https://github.com/crazybrake/tnom/issues) blocks it.

values: yes, part (a part of the scenario is covered), no.

## scenarios

| # | scenario | stage | auto | live | blocks |
| --- | --- | --- | --- | --- | --- |
| 1 | the owner runs `tnomd` on the own host, it starts again after a reboot, and it keeps its data | E | yes (password sources: `server_process.rs` at `09e66b0`) | none recorded | — |
| 2 | a friend starts a profile from a voucher of the owner (terminal, macOS) | B | yes (core) | none recorded | prove script uses enrollment |
| 3 | a friend starts a profile from a personal invitation, with no voucher | C | yes (core) | none recorded | — |
| 4 | two people chat in a direct chat: verify, send, receipts, unread, delete a message, delete the chat | first chat, D | yes (core, terminal; delete here: core, app, GUI at `2d6095f`); deleted unread at `93d88fa`; closed composer at `05d0d77` | part: delete on a down server, GUI, macOS (2026-11-21, `ec5c8e3`) | — |
| 5 | a group: create, invite by a one-time code and by a link with approval, roles, remove, leave, events, own names | groups, D | yes (core, terminal; first-text queue: groups at `173cfbc`); deleted unread at `93d88fa`; removed-member leave at `9324cdb` | part (2026-11-21) | join note of a one-time code |
| 6 | a member with no access asks another for access in a chat and gets it; the new member invites later | C, D | yes (core; notice and texts: app at `2d6095f`; access line and delay at `09e66b0`) | fail (2026-11-21); the new notice is not checked yet | step 1 of `/access accept` not proven |
| 7 | a person links a second own device; each chat, group, and leave reaches both | devices 1-3a | yes (core; moved-chat line at `09e66b0`) | none recorded | — |
| 8 | the own names, chat names, verified marks, and read markers are the same on each own device | 3b | yes (core: `devices_sync.rs` at `8e2a2c7`) | no | live check on two own devices |
| 9 | a new own device gets the saved messages and the history of each chat | 3c | yes (core: `history_move.rs`, `saved.rs` at `ac92cb8`) | no | live check |
| 10 | a profile opens again after a restart, with Touch ID on macOS; a crash loses no sent message | GUI, first chat | yes (core; Enter keys: GUI at `2d6095f`) | part: Enter in the login window, GUI, macOS (2026-11-21, `ec5c8e3`) | — |
| 11 | the server is down for a time, and the clients go on when it comes back | first chat, B | yes (core, terminal; per-server state: app, GUI, terminal at `2d6095f`) | pass: one server off and on, GUI, macOS (2026-11-21, `ec5c8e3`) | — |
| 12 | a new client version opens the profile of the old one; a new server version keeps the data of the old one | release data | yes (`samples.rs`, `schema.rs`, vault tests) | no | the sample of 0.1.0 at the release |
| 13 | a new user learns at the first start and in the documents that with no backup a lost device is a lost profile | release data, backup | yes (`the_first_start_says_what_a_backup_is_for` in `im-gui` and `im-tui`; README.md) | no | the owner's look at the first start |
| 14 | a friend keeps an older client of 0.1.x after the server is updated, and the chats go on; a new feature asks for an update of the client | release data | yes (`each_stored_frame_parses_and_gets_a_reply`, `an_unknown_operation_gets_invalid_and_the_connection_stays`) | no | the frames of 0.1.0 at the release |
| 15 | a friend in a network that blocks Tor reaches the onion server of the owner with Snowflake or own bridges (terminal, macOS); the server host stays hidden | Tor | yes (onion path: `im-net`, `im-app` worker, `server_process.rs`; live onion and Snowflake: `crates/im-tor/tests/live.rs`, ignored) | part: onion `tnomd` on Linux behind `tor`, macOS GUI, direct Tor, setup by voucher and a chat (2026-12-11, `c8927a3`) | Snowflake in a network that blocks Tor; the terminal client |
| 16 | a person who lost all own devices reads the old chats on a new device with a backup file and 24 words, with no server, and comes back into a direct chat and a group after one other member who can write came online; the lost devices are out of both | backup, parts 1 and 2 | yes (`im-evidence`: `backup.rs`, `comeback.rs` with `a_full_loss_and_a_full_return`, `the_sample_archive_of_version_1_reads`, `the_sample_archive_of_part_2_reads`; full workspace run of 2026-12-27, `83f1914`) | no | a key on the primary, an archive on the Mac, a restore into a new profile with the network off, the same file on the iPhone; then with the network and one member who can write online: the return into a direct chat and a group, a text in each direction, the line on an old device that still runs |

## live check reports of 2026-12-12

the owner reported these results in the release walkthrough. the checkout
at recording is `665c379`; the owner confirmed macOS and iOS clients. the
tested binary commits and the client used for each earlier step are not
confirmed, so these reports do not close the scenario marks above. iOS
checks do not replace terminal checks for release 0.1.

- scenarios 1 and 11, part: after a manual server restart with the same
  profile and password, the clients reconnected and messages arrived. host
  reboot and automatic server start remain unchecked.
- scenario 2: the owner completed the voucher first-start walkthrough.
- scenario 4, part: a direct chat was created, the verification code was
  compared, and messages arrived in both directions. the GUI direct-chat
  unread count appears and disappears at once. deleting the chat on one
  side leaves it on the other, but the macOS composer remains editable and
  a send says "Setup pending; draft kept" after the peer left. receipts and
  message deletion remain unchecked in this run.
- scenario 5, part: deleting an unread group message does not reduce the
  unread count. the affected counter's client is not confirmed yet.
- scenario 5, part: reuse of the one-time group invitation was refused.
  after Accept on iOS, the wait before the group becomes available has no
  visible progress. message exchange in the group is not confirmed yet.
- scenario 5, part: a group-link applicant had no access before approval;
  the owner then approved the request. the iOS waiting text is clipped, and
  the owner found the approval interface unclear. after approval, iOS
  showed a group with two members, but the first message sent at once did
  not arrive and stayed marked with an exclamation mark. the owner
  confirmed delivery of the second message to macOS and a new message from
  macOS to iOS. tapping the first message's exclamation mark shows no
  explanation. the immediate first-send check failed; later exchange works.
- scenario 5, part: the owner removed the iOS participant from macOS. iOS
  showed the removal, and a new message from macOS did not arrive at the
  removed participant. whether the composer prevents sending is not
  confirmed yet. the owner also reported that a removed participant cannot
  leave through the group menu, although leaving through the chat list
  works; see [the defect list](https://github.com/crazybrake/tnom/issues).
- scenario 5, part: the test participant joined again with a fresh
  invitation, then left. the exit event appeared on macOS, and a new
  message did not arrive at the participant who left. the member-list
  update is not confirmed yet.
- scenario 5, fail: in a later attempt, rejoining after leave or removal
  through a fresh one-time invitation failed. the owner confirmed that the
  code was new and the affected client is iOS. after Accept, the window
  closes, but the group does not appear. whether both leave and removal
  cause this remains to be checked. later rejoins succeeded through a
  reusable link and through fresh one-time codes, both after an app restart
  and without one. the initial failure is intermittent and stays open; a
  restart requirement is not established. see
  [the defect list](https://github.com/crazybrake/tnom/issues).
- scenario 5, part: the owner confirmed all three name checks. a group
  title changed on macOS reached iOS with a rename event; a personal chat
  name set on iOS did not change the macOS title and survived an iOS app
  restart.
- scenario 13, fail: no backup warning appeared during first start. see
  [the defect list](https://github.com/crazybrake/tnom/issues).

## focused automated check of 2026-12-12

source commit: `665c379`. 29 selected tests passed; four diagnostic
assertions failed and reproduced open defects. no product fix was made.

- confirmed defects: deletion does not reduce unread; a first send after
  approval can fail despite a Ready snapshot; native group Info blocks a
  removed participant from leaving; a closed direct chat has no read-only
  composer state. see
  [the defects](https://github.com/crazybrake/tnom/issues).
- passed: reader restrictions and promotion back to member, admission
  policy, approval and join retries, leave/removal rejoin, eight repeated
  rejoin cycles without restart, direct unread in the core, phone list
  unread guard, approval controls, URL confirmation, and first-start
  welcome and backup-hint checks.
- limits: the backup-hint test checks text, not its visibility in the
  owner's build. the disappearing GUI count and intermittent iOS rejoin
  were not reproduced. native iPhone layout and approval clarity were not
  checked by these Rust tests.
- not run: the full workspace, coverage, terminal proof, Tor and Linux
  checks, physical iOS or simulator checks. native macOS app inspection
  failed because the UI tool session expired. GPUI fixture tests did run.

diagnostic tests were kept as a local patch outside the normal test suite.
the live marks and release scope above are unchanged.

## first group text fix of 2026-12-12

fix commit: `173cfbc`, on `fix/group-first-send`. a member with SEND can
queue text after its welcome while waiting for its write token. the flush
waits for access, then appends it without a manual retry. this also covers
a one-time code and a restart with queued text.

validation: all 105 groups tests, three sync module units, and the full
workspace (2262 passed, 16 ignored) passed. `im-core` library Clippy and
Rust formatting passed. regression checks cover delivery once, no
unauthorized append, and progress in another chat. the initial workspace
attempt was blocked by sandbox loopback permissions; the permitted run
passed. Markdown and links were checked against the existing baseline.

scenario 5 has new automatic evidence; its live mark is unchanged. no iOS
build, installation, or physical acceptance check ran for this fix. the
failed-message indicator's missing explanation remains open in
[the defect list](https://github.com/crazybrake/tnom/issues). the other
release defects remain open.

## deleted unread fix of 2026-12-12

fix commit: `93d88fa`, on `fix/group-first-send`. deleted texts no longer
count as unread in direct chats and groups, and the first-unread position
skips them. the stored read marker and log sequences are unchanged.

225 distinct targeted tests passed, including 106 groups, 41 own-device
sync, and 12 chat-view tests, plus state, own-data, history, app, GUI, and
terminal checks. the regressions cover deleting some or all unread texts, a
restart, later incoming text, and read sync between own devices. `im-core`
library Clippy, Rust formatting, links, and the diff passed; Markdown has
no new lint findings against the base.

the workspace was not repeated for this predicate-only follow-up; its last
complete run is the first-send fix at `173cfbc` above. coverage, iOS build,
install, and physical-device acceptance were not run. live marks and
release scope are unchanged. the disappearing macOS unread badge remains a
separate open defect.

## removed group leave fix of 2026-12-12

fix commit: `9324cdb`, on `fix/group-first-send`. native iOS group Info
allows a removed participant to confirm Leave and remove the closed chat
through the existing action. owner, busy, duplicate, and confirmation
guards remain; membership changes still require Ready.

all 202 tests in the main validation set passed: 23 native participant, 28
chat-menu, 37 group-Info, seven app leave, and 107 group evidence tests.
the new regression failed before the fix on the disabled Leave row; it now
checks the row, action, worker command, and duplicate guard. the
server-backed regression confirms cleanup with the server down. formatting,
links, Markdown delta, and diff checks passed.

no repeat of the workspace, coverage, full GUI Clippy, iOS build/install,
or physical acceptance check ran. the live mark for scenario 5 is
unchanged. the local-name form of a closed group remains a separate finding
in [the backlog](backlog.md).

## closed direct composer and batch validation of 2026-12-12

fix commit: `05d0d77`, on `fix/group-first-send`. expired direct chats are
read-only. an existing draft remains selectable and copyable, with no
editing or send action. final native cleanup preserves the projected draft.
Expired send commands report "This chat is closed; draft kept"; Pending
keeps the existing setup behavior.

targeted validation passed: 768 tests, one ignored. it covers app state,
the GUI library, chat views, direct-chat evidence, and terminal screens.
the server-backed peer-leave test also keeps a draft after profile reopen.
`im-app` library Clippy, formatting, links, and Markdown delta passed.

all workspace targets for the four-fix batch were checked: 2276 passed, 16
ignored. the initial workspace run stopped at the SIGUSR1 process test,
whose helper could match "listening on" before signal handlers were
registered. test-only commit `d2ffc9a` waits for the later async ready
line. all 41 process tests then passed; validation continued with remaining
server tests, token, Tor, terminal, wire, load, and all doc targets. the
total combines prior passing targets with the continuation, replacing the
failed process target; no complete rerun was needed.

no coverage, full GUI Clippy, native app build, install, or physical
acceptance check ran for this fix. scenario 4 has new automatic evidence;
its live mark and the release scope remain unchanged. the four reproduced
walkthrough defects are fixed in this branch. the other open owner reports
remain in [the defect list](https://github.com/crazybrake/tnom/issues).

## real-server automatic check of 2026-12-12

source commit: `857a415`, on `fix/group-first-send`. the
[remote-service report](evidence/2026-12-12-real-server.md) records actual
terminal onboarding by voucher, encrypted reopen, and bidirectional text
through the owner's onion server and embedded Tor. recipient bytes were
checked. app sessions also passed direct and group unread deletion,
one-time group admission, reusable-link approval, first-text delivery,
member removal, and local leave after removal.

the real GUI views passed keyboard send and receive with a headless Metal
renderer, unread retention in the list, and a closed direct chat retaining
its read-only draft. the actual terminal first-start form displayed the
no-backup warning. this adds automatic evidence for parts of scenarios 2,
4, 5, 10, 13, and 15; it is not an owner live acceptance check. the
scenario table's live marks and the release scope are unchanged.

one initial contact-code attempt exceeded the 180-second harness deadline;
a retry on the same profile succeeded. the cause is unclassified in the
[backlog](backlog.md#real-server-contact-code-wait). no full workspace
rerun, coverage, Clippy, server restart, Snowflake, Touch ID, or physical
iPhone UI check ran in this task.

## publication preparation

preparation uses the
[approved plan](superpowers/plans/2026-12-12-publication-prep.md). original
project work uses [MIT](../LICENSE), with required upstream licenses
retained. [source publication](publication.md) preserves the full `master`
ancestry in a sanitized copy, with owner GPG signatures. original history,
original signatures, and private audit evidence stay private. no GitHub
publication is performed by the preparation stage.

source preparation does not close the live defects or make a binary ready
for distribution. [licensing](licensing.md) lists the exact-dependency
notice and future store gates. the retired standalone iOS input experiment
has been replaced by the production-backed test hosts; protocol and storage
compatibility fixtures remain in scope.

## release steps

1. on the release commit, make the sample of the release:
   `TNOM_SAMPLES_OUT=$PWD/samples/VERSION TNOM_SAMPLES_VERSION=VERSION TNOM_SAMPLES_COMMIT=$(git rev-parse --short HEAD) cargo test -q -p im-evidence --test samples make_samples -- --ignored`.
2. commit `samples/VERSION/`; never change or delete a sample of a release:
   each later build must open it.
3. run `cargo test -q -p im-evidence --test samples`.

a new version of the backup file, or a new part in it, gets a stored file
too:
`TNOM_ARCHIVE_OUT=$PWD/samples/archive-NAME.tnombackup cargo test -q -p im-evidence --test samples make_archive -- --ignored`.
never change an old one. `archive-1` is of part 1 and has no keys;
`archive-1-keys` is of 2026-12-27 and has the copy of the keys. the
recovery key of both is a value in the test, and their server was a test.

a new schema step of the server or of a vault comes with its test on the
samples ([storage.md](storage.md)). `samples/0.1.0-pre` is made from the
code of 2026-12-03, before the release, so that the tests run from the
start.

## audit findings

found on 2026-11-21:

1. the core is well covered: about 300 end-to-end tests in
   `crates/im-evidence/tests/`. the layer between the core and the screens
   is not: the worker and the state of `im-app`, and the GUI views. each
   defect that the owner found on 2026-11-21 is in that layer. an example:
   `one_gateway_down_leaves_the_others_working` passes in the core, but the
   GUI marks each chat "offline", because the worker makes one flag of the
   whole sync.
1. no live check is recorded with its commit. "live" in the table above
   comes only from
   [GitHub Issues](https://github.com/crazybrake/tnom/issues).
1. the [manual check of tnom-gui](evidence/gui-manual-check.md) starts from
   a server code and an enrollment. stage E removes the enrollment, so the
   list needs the voucher and the invitation start.
1. `scripts/prove_first_chat.py` starts its profiles by enrollment
   (`explicit_setup_enrollment`). stage E must move it to vouchers, or the
   terminal proof stops.
1. scenario 12: stage C needed a new server database; the owner decided
   that this is not allowed after the release of 0.1. no own rule of
   updates was found: the profile and the server database need a version
   and steps from each released version, and the repo needs stored samples
   of each released profile and database, with tests that the new build
   opens them (the same idea as "protocol rules for the release" in the
   [backlog](backlog.md)).
1. scenario 16: the automatic tests cover both parts of the backup. the
   live check of the return, with real devices and a second person, is
   open.
1. scenario 14: version 4 of the protocol has `hello`, named features, and
   the code `upgrade`, so a new feature can ask for an update. no test
   keeps the frames of a released client and checks that a new server takes
   them; the backlog item "protocol rules for the release" proposes the
   stored samples. this item is now in 0.1.

## blockers

the defects in [GitHub Issues](https://github.com/crazybrake/tnom/issues)
that block a scenario are in part 0 of stage E
([plans](superpowers/README.md), "the next stages"). stages E, 3b, and 3c
are merged. the order of the work up to the release:

1. removal fixes and server statistics: the cheap residuals of device
   removal, the test hooks out of the executables, and new totals and dates
   in `stats.json`.
2. the load tests: 100 real clients with crashes, and the server with 1000
   and 10 000 connections; done, see [load.md](load.md).
3. the security residuals of device removal: tokens of a direct chat, the
   manage token of a removed device of a manager, the names in a self group
   commit. each with a short design.
4. the fixes that the load tests ask for: merged on 2026-12-10 (a group
   limit of 300 with the tree out of the welcome, the check before an add,
   reconnect pauses of at most 5 s, `tnomd --setup` with no terminal).
5. Tor: onion servers and bridges in `tnom` and `tnom-gui`
   ([design](superpowers/specs/2026-12-10-tor-design.md)).
6. the backup of a profile and its restore
   ([design](superpowers/specs/2026-12-25-profile-backup-design.md)): part
   1 (the history) and part 2 (the return into the chats) are implemented
   on `feat/backup-1`; the live checks and the merge are open. part 2
   changes the group rules, so each member needs the new version.
7. the live checks of the owner, scenario by scenario (a list of steps for
   each).
8. the release steps below.

## iOS automatic Tor recovery check of 2026-12-17

this work touches the connection recovery in scenario 11 and the onion
transport used by scenarios 3, 5, and 15. the retained foreground path
sends its restart directly to the Tor control thread while a worker dial
waits. the selected bridges are preserved, and repeated active
notifications do not restart a healthy engine.

the blocked-dial regression failed before the correction. the im-app unit
suite passed 99 tests after it. an isolated iOS Simulator build passed. a
disposable encrypted profile connected through a real onion service, sent a
37-byte multilingual message, received its exact echo, paused and resumed
networking automatically, and repeated the exact-byte exchange. no
bridge-setting action was used. a private fixture driver supplied the
password and the network transitions; it did not simulate a long OS
suspension. existing profiles were not replaced.

this check does not change release scope or the scenario table's live
marks. physical-device acceptance, long suspension, and a blocked network
with bridge transports were not run for this correction. native invitation
layout checks are separate from this network check.

## iOS invitation feedback and layout check of 2026-12-17

this changes the iOS personal invitation presentation for scenario 3. a
failed creation now shows its reason above the form and keyboard. retry
keeps the selected server and fields. the result uses a plain page with a
square QR and full-value Copy and Share, without a form-cell disclosure.

seven focused native checks passed: square QR in portrait and landscape,
Copy and return navigation, the system Share sheet, error visible with the
keyboard and retry, pending-result dismissal, and large text in the form.
the failure and landscape checks were rerun after replacing a stale test
runner. the full native suite and physical-device acceptance were not run.
this does not change the release scope or scenario live marks.

## iOS native header menu checks of 2026-12-17

this changes the iOS entry points for chat actions in scenarios 3 through 5
and 7. a circular ellipsis replaces plus in Chats. UIKit menus open beside
the list and chat header buttons, with the existing role restrictions and
confirmations. tokens bind actions to the visible source and current chat.

eight native contract tests and two UI cases passed: ordinary list-header
tap and Settings routing, and programmatic chat-header opening with only
permitted actions. the current iOS Rust bridge check, scoped Clippy, and
full Simulator build and link also passed. existing GUI token, permission,
and locking regressions are part of the 537-passed/1-ignored library run.
external-keyboard hardware, iOS 17.0 through 17.3 fallback, and
physical-device acceptance remain separate checks. no release scope or live
mark changes.

## iOS fractional header bounds fix of 2026-12-18

owner report: the Chats ellipsis did not respond. in the actual GPUI app,
normal-size list/chat menu taps and return from Settings passed, while a
large-system-text launch drew the list icon without its native button.
standalone UIKit tests had not covered this geometry boundary.

the visibility check compared bounds with their intersection.
reconstructing a contained fractional rectangle can round its height from
44 to 44.000008, so exact equality rejected the visible button. the
correction compares rectangle edges and positive dimensions instead.
clipped sources remain rejected; source-token and permission validation are
unchanged.

`native_header_menu_accepts_contained_fractional_bounds` failed before the
fix. after it, the GUI library passed 538 tests with 1 ignored, scoped GUI
Clippy passed, and the Simulator library/application build passed. the same
actual-app large-text tap test that failed now opens the native menu. the
fixture replaces only the credential read for a disposable encrypted
profile; production rendering and menu routing are exercised.

this affects the header entry points described in the prior menu report.
source `9f97bf8` was built for iPhone, signed and installed in place;
installation and bundle continuity were verified. the app was not launched.
the common workspace gate then passed: 2330 tests passed, 16 ignored, no
failures. the first sandboxed attempt failed at local TCP bind permission;
the completed gate allowed loopback sockets. a read-only whole-branch
review found no critical, important, or minor findings. physical
acceptance, long OS suspension, hardware keyboard, and the iOS 17.0 through
17.3 fallback remain separate execution checks. no release scope or
scenario live mark changes.

## iOS list and header checks of 2026-12-18

this changes the iOS entry to direct and group actions (scenarios 4 and 5),
without changing their scope or acceptance marks. the two header buttons
now share a filled circular UIKit style, native press feedback, and
standard anchored menus. long-press menus are unchanged. the list has
server sections and hides its scroll indicator after scrolling stops.

focused checks: 10 chat model, 6 sidebar, 5 header binding, 25 root, 28
chat menu, the private-title centering regression, and the narrow-header
connection regression passed during this work. the final iOS 26.4 native
fixture passed 5 header/search contracts and 2 UI checks. these include
real touches on both buttons while regular polling runs, and opening the
menu with the native search keyboard visible.

later owner reports found weak or missing feedback inside the chat, a color
change during swipe-back, and corrupted dots after menu dismissal. at the
owner's request, both controls now use an ordinary system UIButton with a
filled configuration and primary-action UIMenu. custom button subclasses,
press effects, symbol resizing, and secondary presenter buttons are
removed. UIKit owns the full press/menu lifecycle. resting colors still
come from the same Rust theme as the rendered header. private chat titles
without a subtitle remain centered vertically.

the final standard-control correction is checked by comparing button
screenshots after three menu open/dismiss cycles in each header, and by
opening a menu with the native search keyboard visible. the native
contracts check that regular polling preserves the standard controls.

the actual Simulator app built. earlier visual checks in its installed
bundle stopped at the welcome screen, so no unlocked-profile acceptance is
claimed. the phone received the shared-theme version before the later
report of corrupted dots; the standard-control correction was then built,
signed, and installed in place at the owner's request, without launch. the
owner then confirmed that the standard header controls work on iPhone. only
the button acceptance is confirmed: the owner finds restoration after menu
dismissal slightly too strong, recorded as a follow-up. other physical
acceptance and external-keyboard checks remain pending. no temporary
tracing remains in the source. full workspace tests were not repeated for
this bounded native UI change.

## native iOS Settings checks of 2026-12-20

this stage changes the Settings path for scenarios 7–11 and 15, without
changing release scope or acceptance marks. native Devices separates
authorization from QR output and labels exact device identities and
transfer destinations. app369, GUI548 (one ignored), device88, transfer27,
and terminal-screen78 tests passed. on iOS 26.4, a profile-free native
fixture passed ten contract and seven UI checks, including password retry,
biometric success/refusal, child cancellation, QR expiry, same-name
removal, and replacement of a SAS request. the actual unsigned Simulator
app built. actual-host profile/messaging acceptance and physical device
checks remain pending. the existing background CPU and long-suspension Tor
defects remain open.

## independent connection setup checks of 2026-12-25

this follow-up changes connection recovery and the status shown in
scenarios 10 and 11, without changing scope or acceptance marks. a blocked
primary onion dial reproduced delayed direct confirmation. independent
transport setup passes the mixed-server regression and the worker module
(65 tests), gateway module (8), network crate (13), connection-pool cases
(3), Settings adapter (19), and session cases (11). direct needs its own
real reply; pause invalidates old confirmation and attempts. slow RPCs on
established connections still share the worker. terminal screen (78) and
GUI header (5) checks passed. the final-source actual-app Send and
Reconnect checks passed on iOS 26.4; the local recipient received the exact
37-byte test text. a local blocked-Tor fixture confirmed direct in about
210 ms after removing the startup polling wait. a Send/dial-failure race
fix passes the worker tests, scoped Clippy, and the final Simulator
rebuild. owner phone acceptance remains pending.

## iOS integration checks of 2026-12-25

merged into master on 2026-12-25, including native Settings/session and
usability follow-ups. implementation integration does not close the live
checks still tracked in GitHub Issues.

the final workspace run passed 2397 tests with 16 ignored and no failures.
workspace Clippy with all targets and warnings denied, the locked workspace
build, formatting, Markdown, relative links, and the Simulator build pass.
this changes no release scope or whole-scenario live acceptance mark.

pre-merge checking found
[issue #79](https://github.com/crazybrake/tnom/issues/79): vertical scroll
was consumed by the virtual list before row-action cleanup. the row now
observes vertical start in capture, retaining hit testing and horizontal
ownership. its regression covers outside release and outside scroll; the
full GUI unit run passed 554 tests with one ignored. the net test module
was moved below production items for the Clippy gate.

on iOS 26.4, the actual app passed native Send and the recipient received
the exact 37-byte fixture. the search case failed once in the combined
Send/search invocation, then passed unchanged alone. a preserved pre-fix
app also passed that case.
[issue #80](https://github.com/crazybrake/tnom/issues/80) retains the
intermittent observation and unproven cause; no assertion was weakened or
live-phone success inferred. tests used disposable encrypted profiles only.
physical phone, battery, and long OS suspension checks were not repeated.
owner acceptance of new GUI/TUI name reset is recorded in #9.

## links and references

- [plans and designs](superpowers/README.md)
- [feature map](features.md)
- [backlog](backlog.md)
- [defects](https://github.com/crazybrake/tnom/issues)
- [testing](../TESTING.md)
