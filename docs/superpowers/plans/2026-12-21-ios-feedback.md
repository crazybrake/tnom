# iPhone Settings and search feedback

## status

commit preparation on 2026-12-25 includes the linked-device name reset,
legacy nonempty-name compatibility and derived-cache refresh, and
independent server transport setup. automated results below remain separate
from owner phone acceptance. the legacy removal limit and slow
established-connection RPCs remain in the backlog; fixed live-defect
entries leave BUGS.md in this commit. bug tracking moved to GitHub Issues
on 2026-12-25; BUGS.md now preserves migration links only.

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

follow-up: the owner found direct confirmation waiting for Tor. the mixed
local TLS regression failed with a blocked primary onion dial. independent
endpoint/pin transport setup now lets background passes skip pending dials
and wake when they finish. private streams stay separate and consume-once;
RPCs and vault work remain serialized. cancellation children, per-server
dial backoff, explicit Send wake, and typed pending states cover lifecycle
and reconnect. the worker 65, gateway 8, network 13, pool 3, Settings 19,
and session 11 tests pass. consumer checks pass: terminal screens 78 and
GUI header 5. final-source actual-app Send and Reconnect checks passed on
iOS 26.4; the recipient received the exact 37-byte fixture text. startup no
longer waits for the one-second poll: the blocked-Tor local fixture
confirmed direct in about 210 ms. a Send/dial-failure race now bypasses old
backoff and has its own regression. final worker, Clippy, and Simulator
rebuild checks pass; phone acceptance remains pending. slow
established-connection RPCs remain in the backlog, not claimed as
parallelized by this change.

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

## Send follow-up of 2026-12-24

the next bounded defect fix replaces visible GPUI Send with a system
UIButton and its standard press feedback. the existing Rust send path,
drafts, validation, keyboard operation and standalone GUI remain. the
internal composer snapshot adds button geometry and enabled state. touch
activation stays bound to the document where it began.

focused composer and Root checks, native contracts and UI checks on iOS
17.5 and 26.4, and an actual-app local-peer send check pass. the peer
received the exact multilingual text once; the keyboard stayed open. the
owner accepted it on 2026-12-25 (#77). own group-name removal passes a
native form check and an existing core peer test; the live report remains
open: the owner confirmed in the latest iPhone build that removal still
fails. actual-app diagnosis follows the linked-device report below.

## own group-name reset of 2026-12-24

the owner clarified that clearing a name restores a much older name. the
linked-device regression reproduces First name after a later name is
cleared: the core used the first nonempty leaf name of the root. single-
device native and actual-host checks missed the cause.

the working fix writes a revisioned name record, including explicit
removal; name resolution takes the latest revision per root. transfer and
adopt preserve the revision in an optional offer field. legacy leaf records
and offers still read. the initial version-two writer broke a deployed text
client's name display. the corrected writer keeps version one and optional
revision metadata, with frozen legacy-reader checks. old receivers still
need a reader update for removal across stale leaves; own writers need
current builds for consistent ordering. permissions and identity rules
remain unchanged. tests cover legacy parsing, three own devices, peers,
group operations and device transfers. 92 core group/MLS checks, 27
transfer checks and 238 group/device integration checks pass; scoped
Clippy, formatting and document checks pass. a current-app linked-device
case on iOS 26.4 confirms both clearing methods, peer updates and restart.
a compatibility run also uses the previous client core and text formatter:
it receives the iOS nonempty rename; its old clear behavior restores the
stale name. reopening that same closed profile with the updated reader
removes the cached hint before any network pass. stored profile and worker
unlock checks cover the cache refresh. the release scope does not change;
commit `732090e` records the fix. the owner first confirmed that old TUI
and old GUI retained a name after clearing; the old GUI restored the first
name. the owner then confirmed that clearing works with both new GUI and
new TUI receivers. [issue #9](https://github.com/crazybrake/tnom/issues/9)
records that acceptance and is closed. older binaries still require a
reader update. no broader live release pass is inferred from this check.

## search reveal follow-up of 2026-12-24

the owner clarified that inactive search is the hidden first item of the
scrolling chat list. it is now virtual item zero, revealed by ordinary
scrolling or by tapping Chats; it scrolls away with chats. the viewport and
header do not move or shrink. native clipping and contact forwarding keep
the system row inside the viewport and allow a drag that begins on it to
scroll without activation. partial-motion and resize regressions cover the
row and chat moving together and the hidden-top anchor after close.

tapping the row activates UISearchBar in the header. the snapshot carries
bounds, clip viewport, active state and filter; inactive edit/submit is
rejected. Back/Esc hides the inactive row, ordinary scrolling reveals or
hides it, and the native pull recognizer dismisses active header search
only. row sizes use matching rounded layout/virtual metrics. focused Rust,
native and current-app checks pass; the owner accepted the search on
2026-12-25 (#78). TLS version/provider migration remains deferred until
after merge.

the owner later clarified an alternating pull toggle for the inactive row:
second pull hides it, third reveals it. the owner explicitly deferred this
follow-up and kept the current scrolling behavior for now. it remains in
[issue #10](https://github.com/crazybrake/tnom/issues/10).

## required behavior

- active search replaces the header and ellipsis in both Chats and a chat.
  this supersedes the earlier requirement to keep the menu visible during
  search. closing search restores the header.
- the search close button has the same control size and right inset as the
  ellipsis. shared padding also applies to the native search frame.
- the inactive search row is the hidden first scrollable list item. a
  downward list scroll reveals it; scrolling up hides it. tapping Chats
  scrolls to it. only tapping the row or an explicit keyboard search action
  activates header search and the keyboard. keep the viewport fixed.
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
- [open defects](https://github.com/crazybrake/tnom/issues)
- [backlog](../../backlog.md)
- [stage table](../README.md)
- [existing Settings plan](2026-12-20-ios-native-settings.md)
