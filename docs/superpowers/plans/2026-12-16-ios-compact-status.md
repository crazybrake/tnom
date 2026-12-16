# compact iOS status implementation plan

> for agentic workers: use superpowers:executing-plans in the current
> session. track each step below; no new implementation session is needed.

**Goal:** keep iOS connection feedback inside existing headers.

**Architecture:** reuse per-server health and the current Status panel.
change only the phone label and layout; retain shared network behavior.

**Tech Stack:** Rust, GPUI, and the existing UIKit application host.

**Spec:**
[approved design](../specs/2026-12-16-ios-compact-status-design.md).

## global constraints

- use Connecting for each pending connection, with no Reconnecting label.
- no permanent status row or phone server-count strip.
- retain separate history progress and healthy-server independence.
- keep current desktop and terminal behavior.

## review focus

- a failed retry must not move the header or list content.
- a healthy chat must not inherit another server's failure.
- tapping a chat connection label opens Status, not Info.
- large text and reduced motion must retain usable status controls.
- history remains visible after removing the redundant server summary.

## task 1: compact header status

files: [header model](../../../crates/im-gui/src/model/header.rs),
[chat header](../../../crates/im-gui/src/views/header.rs),
[sidebar](../../../crates/im-gui/src/views/sidebar.rs),
[status strip](../../../crates/im-gui/src/views/sync_status.rs),
[Status details](../../../crates/im-gui/src/views/info.rs), and
[shell tests](../../../crates/im-gui/src/views/shell.rs), and
[key routing](../../../crates/im-gui/src/views/shell_keys.rs).

interfaces: retain `phone_connection(state, chat)` and the Status action.
use a compact label independent of the active sync-pass boundary.

- [x] update `phone_service_connection_fits_narrow_headers_and_recovers` to
      compare retry/recovery header bounds and the inline list status.
      assert that clicking either connection indicator opens Status.
- [x] update phone model assertions to require Connecting for first
  connection, retry waits, retries, Tor, and resumed foreground checks.
- [x] run the named changed GUI test to establish the failure.
- [x] implement the compact label, stable slots, and click behavior. remove
      the phone summary button from the strip, keeping history.
- [x] verify `status_includes_tor_bootstrap_progress` fails, then show
  progress and a safe failure label in Status.
- [x] add `phone_status_controls_support_tab_enter_and_focus_return` for
      focusable controls, Tab/Shift-Tab, activation, and return from
      Status.
- [x] run header model and shell module tests, then GUI library tests.
      check Rust format, Markdown, links, and the diff. no full workspace
      rerun for this presentation task; reserve it for the final stage
      gate.
- [x] update ABOUT, README, usage, features, architecture, iOS notes,
  defects/backlog, and the stage table; record actual validation.
- [x] commit the completed task. physical acceptance remains separate from
      GUI fixture and simulator checks.

## links and references

- [release scenarios](../../release.md#scenarios)
