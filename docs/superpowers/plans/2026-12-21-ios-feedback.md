# iPhone Settings and search feedback

## status

owner requests of 2026-12-21, in progress in the existing isolated iOS
worktree. the installation commands are committed in `34b8413`; search and
Settings feedback remain in progress. Servers commit `13071a3` was followed
by owner phone review on 2026-12-22. the native header entry,
Connection-only list, concise value rows, and bridge child page are
implemented. the owner authorized commit and push on 2026-12-22; merge
remains a separate owner action. the latest follow-up keeps the saved
theme, uses a plain Reconnect action row with no busy overlay, edits Name
inline through a pencil with Done/Cancel, removes Local name, and returns
direct entry to its source chat/list. entry through Settings keeps that
hierarchy.

latest presentation checks passed: 13 native contract and two UI cases on
iOS 26.4; four focused contract and one large-text UI case on iOS 17.5.
they cover updated Status values, maximum accessibility text, separate
Theme and Chat background groups, and the concise bridge page. the Status
tests failed before the wrapping/height fix. older bridge Rust, adapter,
Root, Info, and Clippy evidence still applies; no Rust or network code
changed in the presentation fix. owner phone acceptance remains pending.
the owner also authorized the stage-5 stand and actual-host test changes in
this commit. commit and push are authorized; do not merge without a
separate owner command.

## required behavior

- active search replaces the header and ellipsis in both Chats and a chat.
  this supersedes the earlier requirement to keep the menu visible during
  search. closing search restores the header.
- the search close button has the same control size and right inset as the
  ellipsis. shared padding also applies to the native search frame.
- a repeated downward pull closes an open chat-list search, using the
  existing close/query policy and preserving ordinary scrolling.
- Connection is only a server list with status below each name and tail
  truncation. the header connection label opens this native page directly,
  with Back to the source chat/list; entry through Settings keeps its Back
  destination. do not show the old Status sheet in the native host.
- server details use standard grouped UIKit label/value rows for name,
  address, and status. Reconnect is a blue table action row, without a
  nested pill or overlaid busy text. a system pencil beside Name enables
  inline editing with Done/Cancel and retained input on save failure. the
  Local name section is removed. native pages retain the selected
  System/Light/Dark theme. omit internal token counts, registration, and
  client protocol details. onion servers show Tor bridges with the selected
  mode and open a separate bridge page. bridge policy remains shared across
  onion servers; Connection has no bridge controls.
- Appearance separates Theme from Chat background. show saving/waiting once
  in a footer. Tor bridges shows controls and one status, with no long hint
  or duplicate bridge summary. Status wraps by word and resizes on content
  and Dynamic Type changes. the reported Snowflake 92% connection failure
  remains a separate open network defect.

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
