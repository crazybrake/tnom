# iOS quality implementation plan

owner instruction: implement directly, choose the details, work in three
parts, commit completed work, and do not push. continue in the existing
isolated iOS worktree. the owner waived further design questions.

## goal and constraints

fix input and device authorization, provide coherent light and dark colors,
then add optional generic notifications apart from message sync. keep GPUI,
encrypted profile data, and the installed profile. notification permission
and registration must never run while the option is off. release scenarios
affected: 3 (invitation), 4 (messages), 7 (link), and 10 (password
authorization). do not change release scope or live marks.

## part 1: input and authorization

- [ ] reproduce repeated wrong link passwords in Devices view tests; retain
      the form, show an inline error, and permit retry.
- [ ] test biometric success, cancellation, duplicate submission, and
  dismissal while a read is pending with the fake platform; wire the
  existing platform provider into Devices without retaining passwords.
- [ ] enable native secure input for the link password panel.
- [ ] reproduce replacement of prior text in the native input boundary; fix
      UTF-16 ranges without forwarding the replaced text twice. check
      composition, deletion, and field transitions.
- [ ] exercise Server access with and without invitation credit; permit
      selection and explain a refusal at Create without bypassing core
      checks.
- [ ] show message time without hover, including on a phone.
- [ ] run Devices, feed, root, and new-chat view tests and the native input
  checks. update README, feature map, iOS notes, and defects. commit.

files: [Devices](../../../crates/im-gui/src/views/devices.rs),
[root](../../../crates/im-gui/src/views/root.rs),
[bridge](../../../crates/im-gui/src/bridge.rs),
[feed](../../../crates/im-gui/src/views/feed.rs),
[new chat](../../../crates/im-gui/src/views/new_chat.rs),
[native preparation](../../../apps/ios/prepare.py).

part 1 evidence: 17 Devices, 11 feed, 9 root, and 20 new-chat view tests
pass. standalone native-range regression passes. final unsigned simulator
build passes. exact keyboard replacement and biometrics on a physical phone
remain unverified.

## part 2: themes

- [ ] add System, Light, and Dark preferences with System as default; use
      the existing GUI settings writer and preserve older settings.
- [ ] define one coordinated palette for surfaces, text, controls, selected
      rows, and message bubbles, with readable contrast.
- [ ] test preference persistence, old settings, theme changes, and text
  contrast. update user docs and feature map. commit.

files: [settings](../../../crates/im-gui/src/model/settings.rs),
[appearance](../../../crates/im-gui/src/views/appearance.rs),
[theme](../../../crates/im-gui/src/views/theme.rs), and Devices.

part 2 evidence: all GUI library tests pass (387 passed, 1 ignored),
including theme selection, persistence, and text contrast. unsigned
simulator build passes. physical-device theme checks remain pending.

review corrections: native commit tests reproduce cursor drift, duplicate
initial composition, embedded-NUL truncation, and missing IME commit
notification. the view-scoped link result prevents an unrelated operation
from releasing authorization; closing and reopening invalidates an older
biometric read immediately. all findings have regression tests.

final parts 1 and 2 verification: workspace 1697 passed, 0 failed, 5
ignored; five standalone native edit regressions and the Python launcher
regression pass. unsigned simulator build, in-place installation, and
fresh-process launch pass. the running simulator follows Light to Dark and
back without restart; both status-bar styles match. these checks do not
prove Face ID, AutoFill, or the original keyboard sequence on a phone.

## part 3: notifications

owner decision on 2026-11-30: use a separate relay with a different public
IP; only it connects to APNs. the message server must have no direct APNs
path, even on failure. notification requests must not expose its address or
hostname. the generic payload, consent, default-off behavior, metadata
limits, and remaining protocol work are recorded in
[the iOS boundary](../../ios.md#planned-push-notification-boundary).

architecture is selected; Apple capability/signing, provider credentials,
relay deployment, and implementation remain pending. no notification code
or OS registration was added. do not mark this part complete or substitute
local-only alerts for remote push.

- [ ] inspect Apple requirements and existing server boundaries; implement
  a separate notification adapter with a strict disabled gate.
- [ ] expose a default-off setting and informed opt-in; no message text,
  sender, chat name, or message ID may enter a notification payload.
- [ ] test disabled startup, enabling, refusal, disablement, and restart.
  token routing must not become a dependency of message sync.
- [ ] document Apple-visible metadata and any external capability or
  provider configuration still required. never label a placeholder as
  working remote push. update code map for each new module. commit.

## verification

start with named failing tests, then each changed module and its callers.
use the existing search-stand target cache. run the workspace once before
final review, with caffeinate; do not run slow full crates per task.
simulator and native-host checks do not establish physical-device success.

## links and references

- [iOS guide](../../../apps/ios/AGENTS.md)
- [iOS design](../specs/2026-11-14-ios-client-design.md)
- [defects](../../../BUGS.md)
- [backlog](../../backlog.md)
