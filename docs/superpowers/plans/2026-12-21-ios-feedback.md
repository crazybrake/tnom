# iPhone Settings and search feedback

## status

the 2026-12-22 Settings follow-up is committed in `af20ec2` and was pushed
by the owner. the 2026-12-24 Connection fixes below are implemented in the
same worktree. the owner reported improvement and authorized commit and
push on 2026-12-24. merge remains a separate owner action.

focused Rust checks passed: worker 63, session 11, Settings adapter 29, Tor
five, Root 28, and one gateway isolation case. scoped Clippy, format,
Markdown, links, and diff checks passed. the current iOS Simulator app
built successfully. final native checks passed: 25 contracts and one
actual-app Reconnect UI case on iOS 26.4; five contracts and two UI cases
on iOS 17.5. earlier iOS 26.4 server UI cases also passed. the full-app
test first exposed a clipped outcome footer; standard self-sizing footer
content and explicit accessibility fixed it, and the final test passed.
phone acceptance remains pending. the owner's prolonged Tor failure and
background work remain separate open investigations.

## connection fixes of 2026-12-24

the owner authorized implementation. Reconnect previously completed after
only dropping the cached connection, before a real network pass. the new
pending request ends on selected-server confirmation or failure, retries
TorNotReady within the normal startup budget, and ends as paused on network
suspension. the native page shows a standard spinner and retained outcome.
bridge controls move into server details; Snowflake uses UISwitch. native
iOS disables automatic fallback so off stays off; other clients keep it.
focused worker, session, adapter, Tor and native checks passed; actual-host
validation passed in a separate disposable Simulator container. the owner
authorized commit and push after review; per-scenario phone acceptance and
merge remain separate.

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
  mode through a Snowflake switch and custom bridge input on the same page.
  bridge policy remains shared across onion servers; Connection has no
  bridge controls.
- Appearance separates Theme from Chat background. show saving/waiting once
  in a footer. onion details show bridge controls and one Tor status, with
  no long hint or duplicate bridge summary. Status wraps by word and
  resizes on content and Dynamic Type changes. the reported Snowflake 92%
  connection failure remains a separate open network defect.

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
