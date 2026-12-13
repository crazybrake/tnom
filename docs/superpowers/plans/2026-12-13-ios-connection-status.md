# iOS connection status implementation plan

> **For agentic workers:** use `superpowers:executing-plans` to implement
> this plan task by task.

**Goal:** make real service attempts and automatic retry waits visible on
iOS.

**Architecture:** publish attempt boundaries from the existing worker.
combine these boundaries with the existing per-server snapshot health in
the phone header model. preserve normal online headers and the retry
schedule.

**Tech Stack:** Rust, im-app events, GPUI, existing spinner.

**Spec:**
[approved design](../specs/2026-12-13-ios-connection-status-design.md).

## global constraints

no new wire or stored state, dependencies, requests, timers, or retry
schedule changes. network work stays on the worker. preserve desktop and
terminal presentation. respect reduced motion. keep failures local to the
affected chat server.

## review focus

- an online server sync must not flash reconnecting.
- a healthy chat must stay normal when another server fails.
- Tor failure must not leave an endless spinner between attempts.
- pause, lock, and worker stop must clear active attempts.
- long waiting text must fit a narrow header without hiding its title.

## task 1: publish real attempt boundaries

**Files:** [worker](../../../crates/im-app/src/worker.rs),
[state](../../../crates/im-app/src/state.rs), and
[session](../../../crates/im-app/src/session.rs).

**Interfaces:** add `Event::Connecting(bool)` and
`AppState::connecting: bool`. true marks the start of a sync attempt; false
marks completion or pause. `online` and each gateway's `problem` retain
their existing meaning. the UI uses attempt state only for a gateway whose
last outcome is unknown or failed.

- [ ] add a worker regression that receives `Connecting(true)` before a
      gated network attempt finishes and receives false after completion,
      including a failed attempt and recovery.
- [ ] add state coverage for first attempt, retry, completion, lock, pause,
      and stop. clear the flag immediately in session pause/lock so a
      blocked worker cannot keep it spinning.
- [ ] run each new test by name before and after implementation.
- [ ] publish boundaries around the sync call, including cancellation and
      snapshot failure paths. do not send progress from rendering or change
      retry backoff.
- [ ] run `caffeinate -i cargo test --locked --offline -q -p im-app --lib`
      for the changed shared modules and callers.
- [ ] update the worker description in
      [architecture](../../architecture.md) and commit the tested change
      with its documentation.

## task 2: show connection states on iOS

**Files:** [header model](../../../crates/im-gui/src/model/header.rs),
[chat header](../../../crates/im-gui/src/views/header.rs), and
[sidebar](../../../crates/im-gui/src/views/sidebar.rs).

**Interfaces:** add
`phone_connection(state: &AppState, chat: Option<&ChatView>) -> Option<PhoneConnection>`.
its result supplies text and whether the spinner runs. keep
`tor_connection` available for existing callers and tests. a healthy chat
returns none even during another server's retry. the list reports partial
failure when any configured server is unavailable.

- [ ] add model tests for unknown first attempt, failed wait, real retry,
      recovery, healthy background sync, two-server partial failure, direct
      chat during Tor bootstrap, and Tor failed wait.
- [ ] run those tests by name; implement the helper and render it only for
      phone mode.
- [ ] use `Connecting…`, `Reconnecting…`, and
      `Server unavailable · Retrying automatically` as approved. retain Tor
      percentages during active onion bootstrap. show a suitable
      partial-server explanation in the list when another server remains
      online.
- [ ] add GUI fixture coverage for chat/list spinner presence, reduced
      motion, normal online content, and a narrow header with two-line
      waiting text.
- [ ] run header model and affected view tests; at branch end run the full
      workspace once with `caffeinate -i cargo test -q --workspace` and
      retain the log.
- [ ] update [README](../../../README.md), [ABOUT](../../../ABOUT.md),
      [feature map](../../features.md), [iOS usage](../../ios.md), and this
      [stage table](../README.md). retain the desktop animation backlog
      item because that work is out of scope.
- [ ] run format, markdown, link, and diff checks. build and check the
      simulator with its existing fixture profile; record any environmental
      blocker without claiming a visual pass.
- [ ] review the whole diff and commit the implementation and
      documentation. leave merge and push to the owner.

## links and references

- [approved design](../specs/2026-12-13-ios-connection-status-design.md)
- [iOS agent guide](../../../apps/ios/AGENTS.md)
- [release scope](../../release.md)
