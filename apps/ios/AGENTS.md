# iOS agent guide

use the inherited [repository instructions](../../AGENTS.md). run all
commands from the active iOS worktree. keep generated files, caches, and
signed builds in this worktree. keep device and signing details in ignored
local files. update the installed app in place to keep its profile.

keep real device names, identifiers, signing details, and local absolute
paths out of tracked project files and commits. use generic placeholders
and repository-relative paths. keep private target details in memory
outside the repository or in ignored local state.

for resumed work, read the active worktree's `.superpowers/CURRENT.md`
before opening source or test logs. use [the entry index][agent-start] to
find one relevant section. keep passed check evidence and pending live
checks separate; a handoff does not require a rebuild or another stand.

## native iOS direction

the owner chose a fully native UIKit interface over the shared Rust core.
this is a settled project direction, not an open toolkit choice. do not
repeat a UIKit-versus-GPUI comparison for each task. follow the
[migration design][native-direction] and its staged boundary.

use standard UIKit controls and their standard behavior first: buttons,
menus, text input, focus, keyboard actions, lists, and navigation. inspect
the existing native implementation and UIKit APIs before adding custom
rendering, gesture handlers, press effects, or restoration animations. do
not reproduce behavior that a standard native control already provides.
reuse accepted native screens rather than replace them again.

Rust continues to own the session, worker, network, Tor, encryption,
profile storage, synchronization, and validation. UIKit owns presentation
and interaction. keep one session and one open profile during migration; do
not move messaging or security policy into the UI host.

migrate in bounded stages: Settings and the session adapter, chat list and
navigation, chat screen and search, remaining entry and device-link
screens, then removal of GPUI from iOS. preserve existing profiles and
behavior. keep the desktop and terminal interfaces intact. temporary GPUI
bridges are transition code, not a reason to build more custom iOS
controls.

## architecture and starting points

the current client still runs parts of the shared Rust GPUI interface in a
UIKit scene. this describes the migration starting point, not the target
architecture. follow native controls through their Rust bridge to the
shared session and worker. inspect the remaining shared GUI only where a
screen or adapter still uses it. the host does not implement messaging or
storage.

| task | start here |
| --- | --- |
| app lifecycle, safe area, keyboard frame, native gestures | [UIKit scene][host], then [Rust bridge][ios-lib] and [phone geometry][mobile] |
| password, Face ID, edit menu | [UIKit adapter][platform], [profile lifecycle][root], [input forms][onboarding] |
| back, chat entry, Info transition | [navigation][shell], [layer order and gestures][shell-keys], [chat header][header] |
| chat list and native search | [native header/search controls](native/HeaderMenus.m), [sidebar][sidebar], [new chat actions][new-chat] |
| header ellipsis buttons and native menus | [native controls](native/HeaderMenus.m), [Rust bridge][ios-lib], [source and action binding](../../crates/im-gui/src/views/header_menu.rs) |
| create or join from a code | [new chat actions][new-chat], [session][session], [app state][state] and [worker][worker] |
| chat actions, group title, member cards | [chat actions][chat-menu], [permissions][chat-model], [Info][info], [group Info][group-info] |
| native participant profile, direct/group Info, and child pages | [UIKit flow](native/Participant.m), [Rust ABI](rust/src/participant.rs), and [bound session](../../crates/im-gui/src/views/root/participant.rs), and [group pages](native/GroupInfo.m) |
| native message and chat-row menus | [UIKit menu](native/MessageMenu.m), then [feed][feed] and [Rust bridge][ios-lib] |
| native message editor | [UIKit composer](native/Composer.m), [Rust ABI](rust/src/composer.rs), and [draft bridge][composer] |
| message input, history, and find | [composer][composer], [feed][feed], [search][search] |
| styles and sheet behavior | existing UIKit screen, then [theme][theme] and remaining [shared controls][views] |
| native app Settings | [UIKit navigation](native/Settings.m), [Backup](native/Backup.m), [ABI](rust/src/settings.rs), and [session adapter](../../crates/im-app/src/native_settings.rs) |
| app and chat settings | [app settings][devices], [navigation][shell], [chat settings][info], [color controls][appearance] |

the bridge calls `Session::tick` after work completes. when model selection
updates already show the right chat ID, check the phone's `Narrow` state in
[navigation][shell] before changing the worker. `Mobile` enables phone
behavior in GPUI tests. the phone code paths should preserve existing
desktop and terminal behavior.

## native message Send

use the system UIButton in the native composer for visible Send. retain the
GPUI layout anchor and keyboard bridge during migration. export the button
bounds and enabled state through the composer snapshot. touch activation
stays bound to its source document token and revision; do not retarget a
held press after chat navigation. preserve the existing Rust preview-send,
draft, read-only, and pending checks. run composer/root tests, the native
composer suite, and a current-app local-peer send check.

## own group-name reset

empty My name in this group submits SetName(None). a name restored after
clear can be a stale copy on another device leaf, rather than a form bug.
keep the shared revisioned name/removal record and its transfer metadata.
cover linked devices and the peer, device removal, restart, and a real-app
UIKit save. single-device form fixtures alone do not cover this defect.
keep deployed version-one name readers compatible for nonempty values;
check a legacy receiver and profile reopen after its cached hint goes
stale. old receivers still need their reader updated for removal across
stale leaves. do not claim that changing the sender patches an old
receiver.

## native server settings

Connection contains only server names and subtitle statuses. the header
status label opens this page too. direct entry returns to the source chat
or list; entry through Settings keeps the Settings Back destination. Root
hands Panel::Status to the native flow; the old GPUI Status sheet is
suppressed only in the native host. preserve desktop/standalone behavior.
server names truncate at the tail. details use standard UIKit value cells
with multiline value height and a standard blue Reconnect action row.
Status wraps by word; only long addresses wrap by character. match the
measurement font and paragraph style to the cell, invalidate visible row
heights when values or Dynamic Type change, and defer hidden-page layout.
Appearance has Theme and Chat background groups; show saving/waiting once
in a footer. bridge controls and one Tor progress value stay on the server
page, without guidance paragraphs or a duplicate bridge summary. Name has a
system pencil button for inline edit with Done/Cancel; no separate Local
name section. keep failed edits and bind saves to the submitted request. do
not place a tinted button over a table row's text. apply the saved theme to
the native window before push and on update. onion details show a Snowflake
switch, one Tor progress value, and custom bridge input on the same detail
page; do not push a Tor child page or put controls in the Connection list.
bridge policy remains shared across onion servers. do not show internal
token counters or protocol metadata. selection and worker actions use the
pinned key; never retarget a stale page by row or storage slot. codec
selection is independent of pagination. run Root routing tests,
native_settings app tests, and native Servers contract/UI checks for
presentation changes; add gateways tests for changes to reconnect or alias
execution.

independent transport dials run outside the profile worker; a pending Tor
dial must not delay direct confirmation. keep pending dial errors typed
through batches and retries. pause cancels attempts and clears cached
confirmation; old child cancellation must survive resume. private streams
stay separate and are consumed once. RPCs and the vault still belong to the
worker. test mixed direct/Tor startup, Send, Reconnect, and pause/resume
when changing this boundary.

Reconnect must remain pending until the selected server confirms a real
network pass or the attempt reports failure. keep TorNotReady retries
within the existing startup budget; never treat a cache reset as success.
show a native accessory spinner and retained outcome, owned by the request.
native iOS disables automatic Snowflake fallback at session startup so an
off switch stays off. other clients retain their default fallback policy.

## search header replacement

on iPhone, the inactive search row is virtual list item zero, initially
hidden above the scroll position. reveal it through normal list scrolling;
it scrolls away with chats. never pin it outside the list or shrink the
viewport when it appears. tapping Chats scrolls to it. keep the header and
ellipsis, without keyboard focus, until the row is activated. the native
row clips to the list viewport and forwards contacts to the existing
scroller; a drag must cancel tap activation and retain its contact through
scrolling. preserve the hidden-top anchor across keyboard/viewport changes.

active search replaces the header and ellipsis in both list and chat.
closing restores them and the hidden first row. native pull dismissal is
for active header search only; do not intercept inactive-row scrolling. use
standard UIKit press feedback, a single-line label with tail truncation,
and Dynamic Type row height. keep the close circle and symbol sized to fit
the header ellipsis control. see the feature map for tests.

## panel transitions

chat-row swipe dismissal observes vertical scroll-start in capture before
the virtual scroller consumes bubble events. keep hit testing bound to the
row and preserve horizontal ownership through release outside the list. the
chat-menu swipe regression covers inside and outside vertical starts.

when a panel takes most of the screen, such as chat Settings, open it with
a swipe-style transition that keeps the previous screen visibly connected
to it. avoid an abrupt modal swap. keep the opening and closing motion
consistent with swipe-back navigation.

## keyboard operation

every screen, menu, and sheet must work with an external keyboard. provide
a visible focus indicator and a predictable Tab and Shift-Tab order for
interactive controls. support keyboard activation for all actions that a
touch can perform. Esc dismisses the top menu or sheet or returns to the
previous screen. in chat screens, show focus indicators for keyboard
navigation and hide them after touch. retain logical focus, the text caret,
and the draft.

Return in a single-line form field runs the primary action with the same
validation as the button. for example, Return in the New group name field
runs Create. in the multiline message composer, Return inserts a line break
and Cmd-Return sends. keep standard cursor movement, selection, and editing
shortcuts in text fields.

when changing a form, check its main action with the software Return key
and an external keyboard. check focus navigation and Esc with the external
keyboard.

## local installation commands

use `make ios-build` to compile and sign, then `make ios-install` to
install without another build or launch. `make ios-sign` prepares an
existing Rust device build. the private target is in ignored `Device.local`
beside the scripts. never copy its real value into examples or tracked
files. installer changes use the small Python checks in
[test_install.py][install-tests].

## verification

1. start with a named Rust test in the owning module. read existing
   `phone_` tests near the code before rebuilding the iOS app.
2. native control changes need a check in the actual iOS application, not
   only a standalone UIKit fixture. cover the bridge, hit testing, host
   polling where present, and return from other screens. check ordinary and
   accessibility text sizes with real safe-area geometry; report the OS
   versions actually tested.
3. verify layout and gestures in the simulator before using a phone. check
   keyboard geometry in portrait and landscape when the change affects a
   form. launch the existing simulator copy and keep its fixture profile.
   for fixture login, focus the field, wait for the keyboard, type the
   entire password with the host keyboard, and submit. the simulator
   clipboard can differ from the Mac clipboard.
4. use [build and run][build] for the target and sign only for a device
   install. leave outputs in the iOS worktree. verify install and launch
   separately. note the difference between a GUI fixture test, a simulator
   check, and a live device check.

```sh
CARGO_TARGET_DIR="$PWD/.superpowers/search-stand-target" \
  caffeinate -i cargo test --locked --offline -q -p im-gui --lib TEST_NAME
bash apps/ios/build.sh
bash apps/ios/run.sh SIMULATOR-UUID
bash apps/ios/test-input.sh SIMULATOR-UUID
```

the native input suite uses a separate UIKit test host. it exercises input
and biometrics without a real profile. the pinned backend and build layout
are in [the platform notes][backend]. follow the current worktree source
when a dated handoff differs from it.

## links and references

- [short agent entry index][agent-start]
- [native interface direction][native-direction]
- [feature map](../../docs/features.md)
- [iOS usage and build notes](../../docs/ios.md)
- [live device defects](https://github.com/crazybrake/tnom/issues)
- [iOS follow-ups](../../docs/backlog.md#ios-keyboard-and-modal-findings)

[host]: native/main.m
[platform]: native/Platform.m
[ios-lib]: rust/src/lib.rs
[mobile]: ../../crates/im-gui/src/mobile.rs
[root]: ../../crates/im-gui/src/views/root.rs
[onboarding]: ../../crates/im-gui/src/views/onboarding.rs
[shell]: ../../crates/im-gui/src/views/shell.rs
[shell-keys]: ../../crates/im-gui/src/views/shell_keys.rs
[header]: ../../crates/im-gui/src/views/header.rs
[sidebar]: ../../crates/im-gui/src/views/sidebar.rs
[new-chat]: ../../crates/im-gui/src/views/new_chat.rs
[session]: ../../crates/im-app/src/session.rs
[state]: ../../crates/im-app/src/state.rs
[worker]: ../../crates/im-app/src/worker.rs
[chat-menu]: ../../crates/im-gui/src/views/chat_menu.rs
[chat-model]: ../../crates/im-gui/src/model/chat_menu.rs
[info]: ../../crates/im-gui/src/views/info.rs
[group-info]: ../../crates/im-gui/src/views/group_info.rs
[composer]: ../../crates/im-gui/src/views/composer.rs
[feed]: ../../crates/im-gui/src/views/feed.rs
[search]: ../../crates/im-gui/src/views/search.rs
[views]: ../../crates/im-gui/src/views/mod.rs
[theme]: ../../crates/im-gui/src/views/theme.rs
[devices]: ../../crates/im-gui/src/views/devices.rs
[appearance]: ../../crates/im-gui/src/views/appearance.rs
[build]: ../../docs/ios.md#build-and-run
[backend]: ../../docs/ios.md#native-boundary-and-backend

[native-direction]: ../../docs/superpowers/specs/2026-12-18-ios-native-interface.md

[agent-start]: ../../docs/agent-start.md
[install-tests]: tests/test_install.py
