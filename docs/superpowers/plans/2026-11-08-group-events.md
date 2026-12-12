# group events implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:executing-plans (the owner chose inline execution with a
> fresh reviewer at the end). Steps use checkbox (`- [ ]`) syntax.

**Goal:** both clients show a grey system line in the feed of a group for
each join, leave, removal, role change, title change, and admin rights
change.

**Architecture:** `im-core` makes the events from the old and the new group
state in `merged()` and keeps them in the encrypted history;
`MessageView.event` carries the text; the clients draw it and skip it for
unread, search, menus, and selection.

**Tech Stack:** Rust; `im-core`, `im-app`, `im-tui` (ratatui), `im-gui`
(GPUI).

**Spec:** `docs/superpowers/specs/2026-11-08-group-events-design.md`.

## global constraints

- lines at most 75 characters; Simplified Technical English.
- names: alias, else local name (`Chat::name_of`), never the own name; the
  own member is `You`; titles through `clean_text`.
- an event is never sent to the server and never counts as unread.
- old profiles (no `event` field) must read: `#[serde(default)]`.
- test one crate: `cargo test -q -p CRATE 2>&1 | tail -n 30`; the full
  workspace and `scripts/prove_first_chat.py` only before the end.

## review focus

1. an event right after the last read message must not move the "new
   messages" line or the unread count. test in task 1
   (`an_event_is_not_unread`).
1. a member who joins and leaves before a sync gives both lines in order.
   test in task 1 (`join_and_leave_give_two_lines`).
1. a hostile title with bidi or control characters in the line. test in
   task 1 (`a_title_line_is_clean`).
1. the message cursor and the menu of the GUI feed must skip events. test
   in task 3 (`the_cursor_skips_events`).
1. the TUI selection (Alt-Up) must skip events. test in task 2.

---

### Task 1: events in im-core

**Files:**

- Modify: `crates/im-core/src/client/state.rs` (`History.event`,
  `GroupEvent`, `unread`, `first_unread`)
- Modify: `crates/im-core/src/client/group.rs` (`merged()`: compare `old`
  and `group`, push entries)
- Modify: `crates/im-core/src/client.rs` (`MessageView.event`, snapshot
  text)
- Test: `crates/im-evidence/tests/groups.rs`

**Interfaces:**

- Produces: `pub event: Option<String>` on `MessageView` (none for a
  message); `GroupEvent` is `pub(super)`.

- [ ] **Step 1: write the failing tests** in `im-evidence/tests/ groups.rs`
      with the group helpers there:
      `events_show_join_role_title_and_removal` (three members; owner adds,
      makes admin, sets title, removes; each member sees the lines, the
      owner sees `You`), `join_and_leave_give_two_lines`,
      `an_event_is_not_unread`, `a_title_line_is_clean`; in `im-core` unit
      tests of `state.rs`: `an_old_history_entry_reads`.
- [ ] **Step 2: run, expect fail.**
- [ ] **Step 3: implement.** the event entry has `outgoing: false`,
  `delivery: PeerReceived`, `text: ""`, an `id` of `event-<seq>-<n>`,
  and the commit time. `unread` and `first_unread` filter
  `event.is_none()`.
- [ ] **Step 4: run, expect pass;** also `cargo test -q -p im-core`.
- [ ] **Step 5: commit** `feat: keep group events in the chat history`.

### Task 2: im-app and im-tui

**Files:**

- Modify: `crates/im-app/src/search.rs` (`find` skips events),
  `crates/im-app/src/state.rs` (message deletion refuses an event)
- Modify: `crates/im-tui/src/view/feed.rs` (event line: dim, centered, no
  author, no time column), the selection code in
  `crates/im-tui/ src/app.rs` (skip events)

- [ ] **Step 1: write the failing tests:** `search_skips_events`
  (`im-app`), `an_event_is_a_dim_line` and `selection_skips_events`
  (`im-tui`).
- [ ] **Step 2: run, expect fail.**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run, expect pass;** the terminal proof still passes.
- [ ] **Step 5: commit** `feat: show group events in the terminal client`.

### Task 3: im-gui

**Files:**

- Modify: `crates/im-gui/src/model/feed.rs` (`FeedRow::Event(String)`; an
  event does not join a group of bubbles),
  `crates/im-gui/src/views/ feed.rs` (grey centered row; the cursor and the
  menu skip events), `crates/im-gui/src/model/chats.rs` (the preview may
  show an event in the muted style)

- [ ] **Step 1: write the failing tests:** `an_event_is_its_own_row`,
  `an_event_breaks_a_group_of_bubbles`, `the_cursor_skips_events`.
- [ ] **Step 2: run, expect fail.**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run, expect pass.**
- [ ] **Step 5: commit** `feat: show group events in im-gui`.

### Task 4: documents, stand, full check

**Files:** `docs/protocol.md` (groups: events are local, made from the
log), `README.md`, `docs/evidence/gui-manual-check.md`.

- [ ] **Step 1:** stand run (see the handoff: `scratchpad/demo` makes a
  group of three and a join request; `scratchpad/shots` draws the GUI)
  and read a picture of the event lines.
- [ ] **Step 2:** `cargo test -q --workspace` and
  `.cache/pty-venv/bin/python scripts/prove_first_chat.py --probe-burst`.
- [ ] **Step 3:** documents; `markdownlint` gives no output.
- [ ] **Step 4: commit** `docs: describe group events`.
- [ ] **Step 5:** a fresh reviewer (most capable model) on the range of
  this plan; fix the important findings with a failing test first.

## links and references

- [spec](../specs/2026-11-08-group-events-design.md)
