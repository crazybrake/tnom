# plans and designs

## status

this file is the start point of the planning. it gives the order of the
work, the state of each stage, and the next step. update it when a stage
starts, when its branch is done, and when the owner merges it. the state is
of 2026-12-25.

"gateways" is the work on servers (gateways) that give access by
invitation, with no account and no phone number: a person gets in with a
voucher of the operator or with an invitation of a person who is already
in. it has five stages, A to E.

last stages: removal fixes and server statistics, the load tests (report in
[load.md](../load.md)), the security residuals of device removal, and the
fixes from the load tests are merged to `master`. the iOS branches
`feat/ios-swipe-mask` and `feat/ios-message-menu` are merged too
(`33e1a33`). the iOS client is in 0.1 (2026-12-13), not in the App Store.

Tor (onion servers and bridges) is merged to `master` (2026-12-11).

next: the GUI defects of
[BUGS.md](https://github.com/crazybrake/tnom/issues), the change of the
server code from `ims1:` to `tnom:`, the backup of a profile (part 1 is
implemented on `feat/backup-1` and waits for the live check and the merge;
part 2, the return into the chats, is in work: the sealed copy of the keys
is in each file, a member can bring a person back, and the restored client
comes back by itself, and a device that lives gets the root keys with the
words; the terminal and the Mac show all this, and the screens of the
iPhone are in work), then the live checks of the owner, then the release
steps; the order is in [release 0.1](../release.md), "blockers". an async
client core is out of 0.1. see
[the next stages](#the-next-stages).

## how a stage goes

1. feature ideas go to the [backlog](../backlog.md). bugs go to
   [GitHub Issues](https://github.com/crazybrake/tnom/issues).
1. the owner picks a stage. a design (`specs/DATE-NAME-design.md`) records
   the decisions of the owner discussion.
1. a plan (`plans/DATE-NAME.md`) splits the design into tasks. each task
   names its files and its tests.
1. the work goes on a branch `feat/NAME`. the work files of the plan
   (ledger, task briefs, reports) are in `.superpowers/`, out of git.
1. at the end: the full workspace tests, a final review, and the owner
   merges to `master`. residual defects go to GitHub Issues; ideas and
   design follow-ups go to the [backlog](../backlog.md).

the date in a file name is the day that the file started, not a state. the
state is in the table below.

## stages

| stage | design | plan | state |
| --- | --- | --- | --- |
| Reliability and desktop fixes | [GitHub Issues](https://github.com/crazybrake/tnom/issues) | none: one commit for each bug | merged 2026-12-25 (PR #82): #73, #39, #53, #13, #22, #47, #33, #48, #56, tests for #75; workspace 2417 passed/16 ignored, Clippy clean; owner checks remain in Issues |
| Hints and completion of commands | [#51](https://github.com/crazybrake/tnom/issues/51), [#81](https://github.com/crazybrake/tnom/issues/81) | none | merged 2026-12-25 (PR #84); accepted |
| Limits of the text fields, long own name | [#52](https://github.com/crazybrake/tnom/issues/52), [#88](https://github.com/crazybrake/tnom/issues/88) | none | merged 2026-12-26 (PR #86); accepted |
| Look of an own name | [#87](https://github.com/crazybrake/tnom/issues/87) | none | merged 2026-12-26 (PR #90); accepted |
| Own names and aliases up to 128 bytes | [#89](https://github.com/crazybrake/tnom/issues/89) | none | merged 2026-12-26 (PR #91); accepted |
| Backup and restore of a profile | [design](specs/2026-12-25-profile-backup-design.md), [part 1](specs/2026-12-26-backup-part-1-design.md), [part 2](specs/2026-12-26-backup-part-2-design.md) | [part 1](plans/2026-12-26-backup-part-1.md), [part 2](plans/2026-12-26-backup-part-2.md) | part 1 (recovery key, archive, history only to read) implemented and reviewed on `feat/backup-1`, 2026-12-26, unmerged; workspace 2531 passed/17 ignored, Clippy clean; owner check open. the owner opened a backup in the terminal. part 2, the return into the chats: task 1 of its plan (the sealed copy of the keys in each file), task 2 (the device link of version 2), task 3 (the commit of a return and its rule), task 4 (a member brings the person back), task 5 (the restored client comes back by itself), task 6 (the old devices and a lost primary), and task 7 (the worker and the terminal) are implemented, 2026-12-27. next: task 8, the screens of the Mac and the iPhone |
| GitHub bug tracking | owner decision, 2026-12-25 | [GitHub Issues](https://github.com/crazybrake/tnom/issues) | merged into master on 2026-12-25; 70 reports migrated and verified; BUGS.md preserves heading links only; feature backlog remains local; intake template and agent rules use Issues; #9 records owner acceptance of new GUI/TUI name reset |
| iOS server sections and header feedback | owner request, 2026-12-18 | matching circular native header buttons, server sections, transient scroll indicator | implemented with native list search, standard UIButton/UIMenu behavior, shared header colors, and centered private titles; targeted Rust and iOS 26.4 native checks passed; standard controls installed and accepted by the owner on iPhone; menu dismissal restoration feels too strong and is recorded in backlog; other live acceptance remains pending |
| iPhone Settings and search feedback | owner feedback of 2026-12-21 | [bounded follow-up](plans/2026-12-21-ios-feedback.md) | implementation merged into master on 2026-12-25; native Send, hidden first search row, native Connection/server details, request-owned Reconnect and inline bridges; independent direct/Tor transport setup; revisioned names and cache refresh with legacy nonempty-name compatibility; owner confirms new GUI/TUI name reset; workspace 2397 passed/16 ignored, full Clippy/build and Simulator build passed; actual Send and isolated search passed on iOS 26.4; intermittent combined search check is #80; remaining live checks stay in Issues |
| Native iOS interface migration | [owner direction and staged boundary](specs/2026-12-18-ios-native-interface.md) | [Settings and session adapter](plans/2026-12-20-ios-native-settings.md) | stage 1 Settings/session implementation and selected native controls merged into master on 2026-12-25; navigation, Appearance, Connection, Devices and source-bound adapter preserve one Rust session; automated and Simulator evidence recorded in release; remaining owner checks in Issues; next bounded migration stages cover chat list, chat screen and remaining legacy pages; GPUI removal is not complete |
| iOS automatic Tor recovery | retained foreground recovery through the Tor control thread | live report in [bugs](../../BUGS.md#ios-tor-needs-a-manual-no-bridge-tap-to-recover) | blocked-dial regression fixed; im-app 99 passed; isolated simulator build passed; real onion Simulator cold unlock and two exact-byte echo exchanges passed across automatic network pause/resume; accepted by the owner on 2026-12-25 (#14) |
| iOS fractional header bounds | real app regression and edge containment | [check report](../release.md#ios-fractional-header-bounds-fix-of-2026-12-18) | fixed list-button rejection with large text; GUI 538 passed/1 ignored, scoped Clippy and actual app tap passed; 9f97bf8 installed on iPhone without launch; owner acceptance pending |
| iOS menu placement and invitation results | [selected behavior](specs/2026-12-16-ios-menu-layout-design.md) | [plan](plans/2026-12-16-ios-menu-layout.md) | items 14 and 37 implemented; personal result now plain, square, and full width, with failure above keyboard; GUI 533 passed/1 ignored; seven focused native invitation checks passed; items 33 and 35 implemented; GUI 537 passed/1 ignored, native contract 8 passed and UI 2 passed, iOS bridge check, scoped Clippy, and full Simulator build passed; workspace gate 2330 passed/16 ignored and whole-branch review passed; physical acceptance pending |
| iOS menu action corrections | [owner-requested behavior](specs/2026-12-16-ios-menu-action-corrections-design.md) | [plan](plans/2026-12-16-ios-menu-action-corrections.md) | implemented items 34 and 36; GUI 530 passed/1 ignored; native menu unit tests 5 passed; physical acceptance pending |
| Compact iOS connection status | [approved direction](specs/2026-12-16-ios-compact-status-design.md) | [plan](plans/2026-12-16-ios-compact-status.md) | implemented on `feat/ios-usability`; GUI 527 passed/1 ignored; scoped Clippy clean; review fixes checked; physical acceptance pending |
| Connection and history visibility, all clients | owner approval, 2026-12-13 | [plan](plans/2026-12-13-sync-visibility.md) | implemented 2026-12-13; workspace 2304 passed/16 ignored before review fixes; history 22 passed and GUI 519 passed/1 ignored after fixes; iOS build checked; live mixed-server check pending |
| Native Invite someone and saved-chat actions | [approved design](specs/2026-12-13-ios-invite-someone-design.md) | [plan](plans/2026-12-13-ios-invite-someone.md) | implemented; workspace 2314 passed/16 ignored, GUI 525 passed/1 ignored, native 15 passed/1 hardware-Escape skip; installed on both requested phones; live acceptance pending |
| iOS connection status | [approved design](specs/2026-12-13-ios-connection-status-design.md) | [plan](plans/2026-12-13-ios-connection-status.md) | implemented on `feat/ios-connection-status`; workspace 2285 passed/16 ignored before review; late-health review fix passed 426 scoped checks; Clippy clean; online placement restored after owner feedback, GUI 507 passed/1 ignored; simulator build and login icon checked; owner phone check pending |
| Publication preparation for 0.1 | owner-approved sanitized full history and MIT | [plan](plans/2026-12-12-publication-prep.md) | source cleanup reviewed on `chore/release-0.1-prep`; master-only full-history sanitization and owner GPG signing in progress; original history retained; binary notices and acceptance open; no publication |
| Closed direct composer | keep closed chats read-only and preserve copyable drafts | [plan](plans/2026-12-12-closed-direct-composer.md) | merged to `master` by the owner on 2026-12-12 at `05d0d77`; workspace targets 2276 passed/16 ignored after test-helper repair and continuation; physical check pending; release scenario 4 |
| Leave after group removal | use existing cleanup from native Info without requiring Ready | [plan](plans/2026-12-12-removed-group-leave.md) | merged to `master` by the owner on 2026-12-12 at `9324cdb`; 202 main-set tests passed; physical check pending; release scenario 5 |
| Deleted unread text | exclude deleted texts from unread without moving the read marker | [plan](plans/2026-12-12-deleted-unread.md) | merged to `master` by the owner on 2026-12-12 at `93d88fa`; 225 targeted tests passed; physical check pending; release scenarios 4 and 5 |
| First text after a group join | queue authorized text until the write token arrives | [plan](plans/2026-12-12-group-first-send.md) | merged to `master` by the owner on 2026-12-12 at `173cfbc`; workspace 2262 passed/16 ignored; physical check pending; release scenario 5 |
| Equal servers | explicit server choice for new groups and direct codes | [plan](plans/2026-12-11-equal-servers.md) | merged to `master` on 2026-12-11; owner accepted iPhone UI; integration `72c2d10`: workspace 2255 passed/16 ignored; iPhone and simulator builds passed |
| Native group creation | UIKit creation, server aliases, and compact invitations | [plan](plans/2026-12-11-native-group-creation.md) | merged to `master` on 2026-12-11; owner accepted iPhone UI; integration `72c2d10`: workspace 2255 passed/16 ignored; iPhone and simulator builds passed |
| Server management | remembered selection, pinned identity, unused-server removal | [plan](plans/2026-12-11-server-management.md) | merged to `master` on 2026-12-11; owner accepted iPhone UI; integration `72c2d10`: workspace 2255 passed/16 ignored; iPhone and simulator builds passed |
| iOS Tor | same onion routing and bridges with in-process mobile transports | [plan](plans/2026-12-11-ios-tor.md) | merged to `master` on 2026-12-11; integration `72c2d10`: workspace 2255 passed/16 ignored; native transport tests 6 passed; iPhone and simulator builds passed; public bridge and physical Camera handoff checks pending |
| iOS group Info | reuse the accepted UIKit chat Info style without group appearance | [plan](plans/2026-12-11-ios-group-info.md) | merged to `master` on 2026-12-11; owner accepted iPhone UI; integration `72c2d10`: workspace 2255 passed/16 ignored; iPhone and simulator builds passed |
| iOS direct-chat Info | reuse the native UIKit navigation flow | [plan](plans/2026-12-11-ios-direct-info.md) | merged to `master` on 2026-12-11; owner accepted iPhone UI; integration `72c2d10`: workspace 2255 passed/16 ignored; iPhone and simulator builds passed |
| iOS participant screen | native profile and child pages with swipe navigation | [plan](plans/2026-12-10-ios-participant-screen.md) | implemented on `feat/ios-native-participant-screen`; GUI 455 passed/1 ignored; UIKit 8 passed/1 hardware skip; review fix accepted; signed source `70acf8c` installed on iPhone without launch; owner accepted the screen; physical-keyboard check pending; merged to `master`; merged workspace 2134 passed/14 ignored |
| iOS native participant menus | reuse UIKit style and member permissions | [plan](plans/2026-12-10-ios-native-member-menu.md) | implemented on `fix/ios-native-member-menu`; workspace 2093 passed/14 ignored; dynamic Send GUI 446 passed/1 ignored; new UIKit cases passed; signed dynamic-Send update installed on iPhone without launch; participant entry superseded by the accepted UIKit profile; merged to `master` |
| iOS native composer | [design](specs/2026-12-08-ios-native-composer-design.md) | [plan](plans/2026-12-08-ios-native-composer.md) | implemented at `4fdd7a3` on `feat/ios-message-menu`; 434 GUI checks passed, one ignored; native composer 8 passed; installed without launch; owner positive iPhone check on 2026-12-08; legacy fixture failures recorded; merged to `master` at `33e1a33`; 2026-12-24 system Send follow-up implemented and simulator checked; owner phone acceptance pending |
| iOS menu keyboard | retain open composer keyboard across message menus | [menu plan](plans/2026-12-08-ios-message-menu.md) | fixed on `feat/ios-message-menu`; native suite 7 passed plus explicit keyboard regression passed; signed iPhone update installed without launch; owner confirmed keyboard retention on 2026-12-08 (`11221a9`); merged to `master` at `33e1a33` |
| iOS touch focus | keyboard indicators retained; touch indicators hidden | [plan](plans/2026-12-08-ios-touch-focus.md) | implemented on `feat/ios-message-menu`; 427 GUI tests passed, one ignored; signed iPhone update installed without launch; owner touch and external-keyboard recheck pending; merged to `master` at `33e1a33` |
| iOS native chat-list menu | same UIKit presentation as message menu | [plan](plans/2026-12-08-ios-chat-list-native-menu.md) | implemented on `feat/ios-message-menu`; GUI and native checks passed; signed iPhone update installed; landscape preview-scale fix checked and installed; not launched; owner visual recheck pending; merged to `master` at `33e1a33` |
| iOS native message menu | [design](specs/2026-12-08-ios-message-menu-design.md) | [plan](plans/2026-12-08-ios-message-menu.md) | implemented on `feat/ios-message-menu`; workspace, GUI, UIKit and simulator checks passed; signed iPhone update installed; not launched; owner check pending; merged to `master` at `33e1a33` |
| iOS swipe screen mask | [design](specs/2026-12-06-ios-swipe-mask-design.md) | [plan](plans/2026-12-06-ios-swipe-mask.md) | merged into `master`; ancestry verified at `33e1a33` on 2026-12-10; full workspace passed; device check pending |
| iOS background checks | [design](specs/2026-12-05-ios-background-design.md) | [plan](plans/2026-12-05-ios-background.md) | no app-imposed refresh delay at `a83c048`; startup fixed at `7fc43d6`; unread badge implemented; hidden-chat read regression fixed; real TLS-to-banner and system badge checks passed with a harness runtime grant; locked-iPhone background notification and badge confirmed by owner at `b78b3a3` after about five minutes; energy checks pending; merged to master at `6070f1c` |
| device lifecycle and verifiable state | [draft ADR](../adr/0005-device-lifecycle-and-verifiable-state.md) | no plan | draft for owner discussion on `docs/keybase-architecture-adr`; no implementation |
| iOS local rebase onto master | owner request, 2026-12-02 | [record](plans/2026-12-02-ios-local-rebase.md) | local rebase and integration checks complete; merged to `master` with `feat/ios-client` (`6ed5549`) |
| access Accept diagnostics | design in plan; owner report | [plan](plans/2026-12-02-access-accept-diagnostics.md) | Accept confirmed on granting iPhone; recipient access check pending |
| first chat | [design][first-d] | [plan][first-p] | merged |
| console UI | [design][console-d] | [plan][console-p] | merged |
| groups: foundation | [design][groups-d] | [plan][groups-p1] | merged |
| groups: roles | [design][groups-d] | [plan][groups-p2] | merged |
| groups: finish | [design][groups-d] | [plan][groups-p3] | merged |
| group admission | [design][groups-d] | [plan][admission-p] | merged |
| group events | [design][events-d] | [plan][events-p] | merged |
| GUI base | [design][gui-d] | [plan][gui-p] | merged |
| GUI groups | [design][gui-d] | [plan][gui-groups-p] | merged |
| GUI redesign A | [design][redesign-d] | [plan][redesign-p] | merged |
| GUI requests | [design][requests-d] | [plan][requests-p] | merged |
| devices 1: binding | [design][devices-d] | [plan][devices-p1] | merged |
| devices 2: link | [design][devices-d] | [plan][devices-p2] | merged |
| devices 3a: chats | [design][devices-d] | [plan][devices-p3a] | merged |
| gateways A: server tokens, vouchers | [design][gw-d], [access][gw-a] | [plan][gw-pa] | merged |
| gateways B: client tokens, gateways | [design][gw-d], [access][gw-a] | [plan][gw-pb] | merged |
| gateways C: invitations | [design][gw-c-d] | [plan][gw-pc] | merged |
| gateways D: join, codes | [design][gw-d-d] | [plan][gw-pd] | merged |
| gateways E: access lines, delay, imd service | [design][gw-e-d] | [part 0][gw-pe0], [main][gw-pe1] | merged |
| rename to tnom | [design][rename-d] | [plan][rename-p] | merged |
| cost of a sync pass | no design | no plan | merged |
| devices 3b: synced data | [design][devices-d], [3b][dev-3b-d] | [plan][dev-3b-p] | merged |
| devices 3c: history | [design][devices-d], [3c][dev-3c-d] | [part 1][dev-3c-p1], [part 2][dev-3c-p2], [part 3][dev-3c-p3], [part 4][dev-3c-p4] | merged |
| async I/O, part 1: server on tokio, watch | [design][async-d] | [plan][async-p1] | merged |
| async I/O, part 2: async client core | no design | no plan | out of release 0.1; not planned |
| release data: schema versions, samples, no-backup text | [design](specs/2026-12-03-release-data-design.md) | [plan](plans/2026-12-03-release-data.md) | merged |
| device removal: any own device, with the password | [design](specs/2026-12-03-device-removal-design.md) | [plan](plans/2026-12-04-device-removal.md) | merged |
| device removal residuals: self log tokens, return to a chat | [design](specs/2026-12-04-removal-residuals-design.md) | [plan](plans/2026-12-04-removal-residuals.md) | merged |
| removal fixes and server statistics | [design](specs/2026-12-05-removal-fixes-and-stats-design.md) | [plan](plans/2026-12-05-removal-fixes-and-stats.md) | merged |
| device removal security residuals | [design](specs/2026-12-05-removal-security-design.md) | [plan](plans/2026-12-05-removal-security.md) | merged |
| load tests | [design](specs/2026-12-05-load-tests-design.md) | [plan](plans/2026-12-05-load-tests.md) | merged; run 1 passed, report in `docs/load.md` |
| fixes from the load tests: group limit, reconnect, setup | [design](specs/2026-12-10-load-fixes-design.md) | [plan](plans/2026-12-10-load-fixes.md) | merged to `master` on 2026-12-10 |
| Tor: onion servers and bridges | [design](specs/2026-12-10-tor-design.md) | [plan](plans/2026-12-10-tor.md) | done on `feat/tor`: tasks 1-8, final review and its fix, the owner's live check (onion server on Linux, macOS GUI, 2026-12-11); merged to `master` |
| iOS client | [design](specs/2026-11-14-ios-client-design.md) | [plan](plans/2026-11-14-ios-client.md) | merged to `master` with `feat/ios-client` (`6ed5549`); live checks in progress |
| iOS keyboard dismissal | existing iOS design | [plan](plans/2026-11-21-ios-keyboard-dismissal.md) | implemented and live checked; merged to `master` (`862d447`) |
| iOS password input | existing iOS design | [plan](plans/2026-11-21-ios-password-input.md) | implemented and live checked; merged to `master` (`862d447`) |
| iOS edge back and biometric lifecycle | existing iOS design | [plan](plans/2026-11-21-ios-edge-back.md) | implemented and live checked; merged to `master` (`862d447`) |
| GUI chat order and iOS chat entry | existing iOS design | [plan](plans/2026-11-21-chat-list-recency.md) | implemented and live checked; merged to `master` (`805c398`) |
| iOS pull-down search | existing iOS design | [plan](plans/2026-11-21-ios-pull-search.md) | implemented and live checked; merged to `master` (`adfaabf`) |
| iOS chat actions and controls | [design](specs/2026-11-22-ios-chat-actions-design.md) | [plan](plans/2026-11-22-ios-chat-actions.md) | implemented, simulator checked, and installed |
| iOS notices and verification | live defect reports | [plan](plans/2026-11-28-ios-notices-verification.md) | implemented; automated checks passed; live check pending |
| iOS chat list actions | design in plan | [plan](plans/2026-11-28-ios-chat-list-actions.md) | implemented; automated checks passed; live check pending |
| iOS list separation and overlays | design in plan | [plan](plans/2026-11-28-ios-list-and-overlays.md) | implemented; automated checks passed; installed and launched at `0a4fa50`; live UI checks pending |
| iOS context menu feedback and direct actions | owner requirements in plan | [plan](plans/2026-11-28-ios-context-menu-feedback.md) | installed `18f118d`; live checks pending |
| iOS smart dash replacement | repeated owner report; native UIKit reproduction | [plan](plans/2026-11-30-ios-smart-dashes.md) | five native keyboard regressions pass; phone recheck pending |
| iOS quality: input, themes, notifications | owner instructions, 2026-11-30 | [plan](plans/2026-11-30-ios-quality.md) | parts 1 and 2 checked and simulator-launched; part 3 relay architecture selected; implementation pending; phone checks pending |
| responsive client | design in plan | [plan](plans/2026-11-26-responsive-client.md) | baseline in progress |
| iOS list swipe and panel follow-ups | owner reports on 2026-11-28 | [plan](plans/2026-11-28-ios-list-swipe-and-panels.md) | checked, installed and launched at `fba7dc0`; live UI check pending |
| iOS first entry and server details | owner reports on 2026-11-28 | [plan](plans/2026-11-28-ios-first-open-server-info.md) | checked, installed and launched at `9990ae1`; live check pending |
| iOS pending verification guidance | owner clarification on 2026-11-28 | [plan](plans/2026-11-28-ios-pending-verification.md) | installed `469c3bc` on both phones; one launch awaits unlock |

## the next stages

the order: Tor, live checks, the release ([release 0.1](../release.md)).
the iOS client is in release 0.1; native interface migration is in
progress.

devices stage 3b syncs the data of a person between the own devices: own
names for peers, chat names, verified marks, read markers, and the last
open chat. stage 3c brings saved messages and the history of a chat to a
new device. see the [multi-device design][devices-d]. both stages are in
[release 0.1](../release.md).

part 1 of the async I/O stage moved the server to tokio and gave the
clients `watch`, so that an idle client does not ask each second. part 2,
an async client core, is out of release 0.1: the client core stays
synchronous on its worker thread, and the screen never waits for it
([coding style](../rules/code.md), "waits and locks").

the load tests ran 100 real clients with crashes (pass: no loss, no copy,
no damage) and measured the server with 1000 and 10 000 connections; the
results are in [load.md](../load.md), and each bottleneck is in the
[backlog](../backlog.md), "load test findings".

the reply with a quote waits for a later stage ([backlog](../backlog.md),
"reply to a message"). the other candidates are in the
[backlog](../backlog.md).

the iOS client is in `master` (its work branch `feat/ios-client` is
merged), with its [design](specs/2026-11-14-ios-client-design.md) and
[implementation plan](plans/2026-11-14-ios-client.md). new iOS work goes on
short branches, as `feat/ios-message-menu`; the live checks of the owner
are open. the iOS client is in release 0.1, not in the App Store.

## links and references

- [Android client discussion](../android.md) (feasibility note)
- [release 0.1](../release.md)
- [backlog](../backlog.md)
- [defects](https://github.com/crazybrake/tnom/issues)
- [feature map](../features.md)
- [project instructions](../../AGENTS.md)

[first-d]: specs/2026-10-30-first-chat-design.md
[first-p]: plans/2026-10-30-first-chat.md
[console-d]: specs/2026-10-31-console-ui-design.md
[console-p]: plans/2026-10-31-console-ui.md
[groups-d]: specs/2026-11-03-groups-design.md
[groups-p1]: plans/2026-11-03-groups-foundation.md
[groups-p2]: plans/2026-11-04-groups-roles.md
[groups-p3]: plans/2026-11-07-groups-finish.md
[admission-p]: plans/2026-11-08-group-admission.md
[events-d]: specs/2026-11-08-group-events-design.md
[events-p]: plans/2026-11-08-group-events.md
[gui-d]: specs/2026-11-07-gui-macos-design.md
[gui-p]: plans/2026-11-07-gui-base.md
[gui-groups-p]: plans/2026-11-08-gui-groups.md
[redesign-d]: specs/2026-11-08-gui-redesign-design.md
[redesign-p]: plans/2026-11-08-gui-redesign-phase-a.md
[requests-d]: specs/2026-11-09-gui-requests-design.md
[requests-p]: plans/2026-11-09-gui-requests.md
[devices-d]: specs/2026-11-10-multi-device-design.md
[devices-p1]: plans/2026-11-10-devices-stage-1.md
[devices-p2]: plans/2026-11-11-devices-stage-2.md
[devices-p3a]: plans/2026-11-12-devices-stage-3a.md
[gw-d]: specs/2026-11-13-gateways-design.md
[gw-a]: specs/2026-11-13-gateways-access-design.md
[gw-pa]: plans/2026-11-13-gateways-a-server-access.md
[gw-pe0]: plans/2026-11-21-gateways-e-part-0.md
[gw-pe1]: plans/2026-11-21-gateways-e-main.md
[gw-e-d]: specs/2026-11-21-gateways-e-design.md
[rename-d]: specs/2026-11-24-rename-tnom-design.md
[rename-p]: plans/2026-11-24-rename-tnom.md
[gw-pb]: plans/2026-11-14-gateways-b-client-access.md
[gw-c-d]: specs/2026-11-15-gateways-c-invitations-design.md
[gw-pc]: plans/2026-11-15-gateways-c-invitations.md
[gw-d-d]: specs/2026-11-20-gateways-d-design.md
[gw-pd]: plans/2026-11-20-gateways-d.md
[dev-3b-d]: specs/2026-11-27-devices-3b-synced-data-design.md
[dev-3b-p]: plans/2026-11-28-devices-stage-3b.md
[dev-3c-d]: specs/2026-11-28-devices-3c-history-design.md
[dev-3c-p1]: plans/2026-11-28-devices-stage-3c-part-1.md
[dev-3c-p2]: plans/2026-11-28-devices-stage-3c-part-2.md
[dev-3c-p3]: plans/2026-11-28-devices-stage-3c-part-3.md
[dev-3c-p4]: plans/2026-11-30-devices-stage-3c-part-4.md
[async-d]: specs/2026-12-02-async-io-design.md
[async-p1]: plans/2026-12-02-async-io-part-1.md
