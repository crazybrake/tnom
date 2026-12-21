# iPhone Settings and search feedback

## status

owner requests of 2026-12-21, in progress in the existing isolated iOS
worktree. the installation commands are committed in `34b8413`; search and
Settings feedback remain in progress. Servers list, details, local names,
and Reconnect are complete; 28 adapter, 60 worker, and 20 gateway tests
passed. native server contract/UI checks passed on iOS 17.5 and 26.4. owner
phone acceptance is pending. search code and focused checks are complete;
actual-host verification is pending. preserve the unrelated stage-5 work.

## required behavior

- active search replaces the header and ellipsis in both Chats and a chat.
  this supersedes the earlier requirement to keep the menu visible during
  search. closing search restores the header.
- the search close button has the same control size and right inset as the
  ellipsis. shared padding also applies to the native search frame.
- a repeated downward pull closes an open chat-list search, using the
  existing close/query policy and preserving ordinary scrolling.
- Servers opens a list with text connection status below each name. color
  and blinking supplement the text. a server opens its own information,
  parameters, and Reconnect actions, bound to its stable identity. names
  use one line with a trailing ellipsis; status stays below the name.
  details include full name, address, route, transport, supported client
  protocol, access, and a device-local name.
- Appearance opens a dedicated screen, not a jumping menu. its precise
  entry still needs owner clarification before changing the correct view.

## implementation order

1. installation commands: done. private target; build/sign/install-only; no
   automatic launch. six focused Python checks passed.
2. search: update the existing pull handler, header layout, source bounds,
   and native close control. retain one session and current search actions.
   tests: `phone_downward_pull_toggles_list_search`, phone header/search
   tests in Shell/Root, and native header/search contract tests.
3. server navigation: inspect existing connection and parameter APIs first.
   use owned snapshots and typed worker requests, with stable server keys.
   keep UI input nonblocking. test key replacement, per-server action
   ownership, state labels, and native list/detail navigation. do not
   invent administrative capabilities or network policy for a UI change.
4. Appearance: confirm its entry, reproduce the menu behavior, then change
   that view and its focused native/GUI tests.
5. update matching feature, usage, code-map, and agent references with each
   change. use focused tests, then a final Simulator check. combine the
   final branch review with the pending Settings review; do not add a
   second review stream or repeat the completed workspace gate by default.

## limits and acceptance

keep actual device selection and signing outside tracked files. use
standard UIKit controls and shared geometry. never leave covered header
controls active. retain draft, selected chat, and source-bound callbacks.
record unsupported Simulator gestures separately from app defects. these
changes affect existing iOS scenarios without changing release scope or
granting new live acceptance marks. no automatic phone installation.

## links and references

- [iOS guide](../../../apps/ios/AGENTS.md)
- [open defects](../../../BUGS.md)
- [backlog](../../backlog.md)
- [stage table](../README.md)
- [existing Settings plan](2026-12-20-ios-native-settings.md)
