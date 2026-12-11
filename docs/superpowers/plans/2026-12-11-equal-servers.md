# Equal Servers Implementation Plan

> **For agentic workers:** use superpowers:executing-plans task by task.

**Goal:** create new groups and direct codes on an explicitly chosen
server.

**Architecture:** a runtime per-server access flag, explicit core methods
and actions, and a shared operation-local GUI choice. preserve stored
self-group bindings.

**Tech Stack:** Rust core/app/GPUI, existing UIKit iOS host.

**Spec:** [approved design](../specs/2026-12-11-equal-servers-design.md).

## global constraints

all servers are equal. multiple eligible servers require a choice. retain
failed group input. no wire/storage migration or self-group relocation.

## review focus

- received server access with no chat must permit creation there.
- offline or removed selected servers must never cause fallback.
- enrollment-only access must differ from an invitation budget.
- concurrent/closed forms must not consume another creation result.
- Return and compact phone layout must retain the server selector.

## tasks

- [x] add red evidence tests in `im-evidence/tests/gateways.rs`; add
  explicit group creation, per-server snapshot access, and unambiguous
  implicit selection. run changed gateway tests and core module tests.
- [x] add explicit actions/commands and target access/budget validation;
      test `im-app/tests/state.rs`, `commands.rs`, `views.rs`, worker
      units, and terminal command parsing. add `--server ID` to
      group/contact forms.
- [x] add a shared server selector model/view, update group/contact forms,
  menus, and asynchronous group result handling. test named GPUI cases
  first, then the changed model/view modules and their callers.
- [x] update README, features, iOS, model, architecture, code map, backlog,
      and this stage table; run one workspace suite before independent
      review.
- [x] build simulator/device and check the simulator. iPhone installation
      is deferred at the owner's request. report live checks separately.
      preserve the existing Tor changes and the main checkout.

## verification

one workspace run completed with 2230 passed, 6 failed, and 16 ignored.
three access tests still assumed a preferred server, two device tests
exposed a lost typed `NotLinked` error, and one terminal assertion expected
a preferred endpoint. after the fixes, the full access file passed 97
tests, both failed device cases passed by name, and all 76 terminal screen
tests passed. the workspace suite was not repeated.

all 13 gateway evidence tests passed. the final GUI suite passed 489 tests
with one ignored. an independent final review found no actionable defects.
Rust formatting, changed-document links, Markdown line lengths, and diff
checks passed. no final full workspace rerun or physical-device test ran.

both final production builds passed: arm64 iOS Simulator and unsigned arm64
iPhone. the isolated simulator UI test passed software-keyboard input and
inspected portrait/landscape layouts. the temporary fixture was removed;
production sources and the normal simulator library were restored. the
separate faint-input observation is in the backlog. phone installation and
live-device acceptance are deferred by the owner.

## links and references

- [design](../specs/2026-12-11-equal-servers-design.md)
