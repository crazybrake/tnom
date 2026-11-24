# plans and designs

## status

this file is the start point of the planning. it gives the order of the
work, the state of each stage, and the next step. update it when a stage
starts, when its branch is done, and when the owner merges it. the state is
of 2026-11-21.

"gateways" is the work on servers (gateways) that give access by
invitation, with no account and no phone number: a person gets in with a
voucher of the operator or with an invitation of a person who is already
in. it has five stages, A to E.

last stage: gateways stage D (a group join that the approver can judge: a
note, a request code, a refusal answer; one envelope for all `im:` codes)
is merged to `master` on 2026-11-21.

next: gateways stage E, the last stage of gateways. see
[the next stages](#the-next-stages).

## how a stage goes

1. an idea or a defect goes to the [backlog](../backlog.md) or to
   [defects](../../BUGS.md).
1. the owner picks a stage. a design (`specs/DATE-NAME-design.md`) records
   the decisions of the owner discussion.
1. a plan (`plans/DATE-NAME.md`) splits the design into tasks. each task
   names its files and its tests.
1. the work goes on a branch `feat/NAME`. the work files of the plan
   (ledger, task briefs, reports) are in `.superpowers/`, out of git.
1. at the end: the full workspace tests, a final review, and the owner
   merges to `master`. the residual findings go to the
   [backlog](../backlog.md).

the date in a file name is the day that the file started, not a state. the
state is in the table below.

## stages

| stage | design | plan | state |
| --- | --- | --- | --- |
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
| gateways E: access lines, delay, imd service | [design][gw-e-d] | [part 0][gw-pe0], [main][gw-pe1] | part 0 merged; main part done on `feat/gateways-e2`, not merged |
| devices 3b: synced data | [design][devices-d] | no plan yet | later |
| devices 3c: history | [design][devices-d] | no plan yet | later |
| rename to tnom | [design][rename-d] | [plan][rename-p] | done on `feat/rename-tnom`, not merged |
| iOS client | no design yet | no plan yet | later |

## the next stages

gateways stage E closes the access work. its scope, from the owner
decisions, the [stage D design][gw-d-d] ("non-goals"), and the
[backlog](../backlog.md):

- a person with an open profile and no registration on a gateway redeems a
  voucher there: done early, with part 0 (2026-11-21): "Enter a code" and
  `/join` take a voucher. left for the main part: a screen that names the
  voucher path for a profile with no access.
- the old access by enrollment goes away: the enrollment secret and the
  server code `ims1:`. a new profile starts only by a voucher or by an
  invitation.
- the start of `tnomd` under a supervisor (systemd, launchd, Docker): the
  password from a file, from systemd credentials, or from the environment
  ([backlog](../backlog.md), "start of the server under a supervisor").
- a grey line at the start of a chat that came to a new device: its older
  messages are on the other own devices ([backlog](../backlog.md), "a moved
  chat says where its older messages are").
- the access ask and the join note, as the owner found them on live devices
  ([defects](../../BUGS.md)): an invited person learns that the access
  works and when the first invitation comes; a one-time group code asks for
  no note.
- the screens that these changes need, in the terminal and in the GUI.

part 0 of stage E fixes defects before the main work (owner, 2026-11-21).
it is merged to `master` (2026-11-21); the login Enter and step 1 of
`/access accept` stay open in [defects](../../BUGS.md). each one is in
[defects](../../BUGS.md) or in the [backlog](../backlog.md):

- `cargo clippy --workspace --all-targets -- -D warnings` passes again with
  rustc 1.99.1: fix the new lints or pin the toolchain (backlog, "access
  and note follow-ups").
- the QR code of an invitation fits a narrow window, and Copy and Close
  stay visible ("the QR code of an invitation goes past the edge of a
  narrow window").
- `/access accept` in the terminal accepts the ask that the chat shows; a
  test repeats the steps of the owner first ("bob cannot accept the access
  ask of dave in the terminal").
- the texts of the invitation balance and of the delay of a new member: "0
  left, next on DATE", and a reason that names the delay ("bob cannot
  accept…", "an invited person gets access but cannot invite, and does not
  learn why").
- Enter runs the main action in the GUI fields: the login window, the
  Status sheet, the group title; a test with a key event ("Enter does not
  unlock in the GUI login window", "Enter does not close the status sheet
  in the GUI", "Enter does not save a new group title in the GUI").
- a chat says "offline" only when its own server is down ("each chat shows
  "offline" when one server of the profile is down").
- a chat on a server that is down can be deleted; the owner picks one of
  the two proposed ways at the start of the design ("a chat on a server
  that is down cannot be deleted").
- the Info of a chat shows only the server of that chat, not each server of
  the profile ("the Info of a chat lists each server of the profile").

the reply with a quote is not in stage E (owner, 2026-11-21): it waits for
a later stage ([backlog](../backlog.md), "reply to a message"). the other
candidates are in the [backlog](../backlog.md). the owner picks the final
scope at the start of the design.

the devices stages stopped after 3a on purpose: the owner put the gateways
first, because access by invitation was needed sooner. the order after
gateways E is devices 3b, then devices 3c, then the iOS client.

devices stage 3b syncs the data of a person between the own devices: own
names for peers, chat names, verified marks, read markers, and the last
open chat. stage 3c brings saved messages and the history of a chat to a
new device. see the [multi-device design][devices-d].

the iOS client has a work branch `feat/ios-client` with no design in this
folder yet.

## links and references

- [release 0.1](../release.md)
- [backlog](../backlog.md)
- [defects](../../BUGS.md)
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
