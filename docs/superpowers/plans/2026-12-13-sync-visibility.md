# connection and history visibility on all clients

## scope

approved by the owner on 2026-12-13: separate connection health per server
from initial history transfer on terminal, macOS, and iOS. expose known
waiting reasons, progress, failure, and confirmed completion. no fake
percentage, protocol change, storage change, or transfer scheduling change.

keep the unfinished native invitation work in the same worktree intact;
commit this task separately. no merge or push.

## implementation

- [x] expose history phase, its gateway, known blocked chats, and verified
      part counts in `im-core` snapshots.
- [x] keep final-part confirmation in memory for the current open session.
      a restart must not infer completion from an empty transfer slot.
- [x] format server and history states in shared `im-app` code.
- [x] show a compact main-screen indication and Status details in each
      client. keep retry controls for failed history and keyboard close.
- [x] verify history, mixed-server delivery, GUI and terminal rendering,
      and the consumers of the shared snapshot type.
- [x] update user documents, feature and code maps, and the defect record;
      report fixture checks separately from live device checks.

## checks

- `im-evidence/tests/history_move.rs`: waiting, restart, partial history,
  duplicate parts, failure and retry, and confirmed completion.
- `im-evidence/tests/gateways.rs`:
  `one_gateway_down_leaves_the_others_working`.
- `im-evidence/tests/devices.rs`:
  `a_peer_with_an_old_client_keeps_the_chat_waiting`.
- `im-core` unit tests of `client::history_move`.
- GUI header/status models, phone Status open/Escape, and header layout.
- terminal `screen.rs`, including history visibility without settings.
- app state, views, and command integration tests; scoped Clippy, Rust
  formatting, Markdown, links, and the diff.

## limits

release scenarios 9 (own history) and 11 (server outage) gain visibility.
release scope and live acceptance marks stay unchanged. iOS stays outside
0.1. the observed delay on the owner's devices is not diagnosed by these
checks. saved notes still share the existing chat-transfer gates.

## result

implemented on 2026-12-13. full workspace: 2304 passed, 16 ignored before
final review fixes. gateway identity regression: 6 unit tests and the
mixed-server delivery scenario passed. after the review fixes, the history
suite passed 22 tests; GUI passed 519 with 1 ignored (including the
separate owner-reported bubble-wrap fix). scoped Clippy, formatting,
Markdown, and links passed. the iOS simulator build passed before the final
review fixes; the final combined build is recorded in the ignored work
ledger. no live mixed-server acceptance or physical keyboard check is
claimed.

the review found queued uploads hidden before log creation and unbounded
desktop Status height. both have focused regressions and fixes. an explicit
history request also stays visible while it waits for the source. an empty
history request without a response is a separate backlog finding.
