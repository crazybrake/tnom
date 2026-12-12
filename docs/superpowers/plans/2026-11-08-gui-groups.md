# gui groups (phase 4) implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** the info panel of a group in `im-gui` shows the members and gives
each group action of the terminal client, by right.

**Architecture:** pure models in `im-gui/src/model/members.rs` decide the
member rows, the sections, and the member menu for a chat; the views in
`im-gui/src/views/group_info.rs` draw them and perform the existing
`im_app::action::Action` values. `im-core` and `im-app` do not change.

**Tech Stack:** Rust, GPUI `gpui-pre =0.3.11`, `gpui-component =0.9.0`.

**Spec:** `docs/superpowers/specs/2026-11-07-gui-macos-design.md`, section
"phase 4 design: groups".

the approved [group admission plan] replaces task 3's optional link
approval control. its core, command, and GUI changes are pending. use that
follow-up plan for admission work; do not add an approval toggle.

## global constraints

- language of code, comments, docs: English (Simplified Technical English);
  lines at most 75 characters.
- a section shows only when the own rights allow it: members and leave for
  each role; member role change with `Rights::GRANT`; remove with
  `Rights::REMOVE`; invite, invitations, requests with `Rights::INVITE`;
  title with `Rights::EDIT`; admin rights only for `Role::Owner`.
- the own member has no menu: there is nothing to verify, alias, change, or
  remove for it (the own name is in "my name").
- Revoke, Approve, Reject send the 1-based place of the row in the last
  snapshot (`Action::Revoke(n)`, `Approve(n)`, `Reject(n)`).
- member actions use IDs: `ShowVerifyMember(MemberId)`,
  `SetRoleOf(MemberId, Role)`, `RemoveMember(MemberId)`,
  `AliasOf(MemberId, Option<String>)`.
- Remove and Leave need a confirmation whose default is Cancel.
- each control works with the keyboard; Esc closes the top sheet.
- text that comes from members goes through `clean_text`.
- test one crate: `cargo test -q -p im-gui 2>&1 | tail -n 30`.

## review focus

1. a member removed or a role changed while its menu is open: the menu must
   act on the member ID, and a stale ID gives the core's notice, not a
   wrong member. test in task 2 (`a_menu_of_a_gone_member_does_nothing`).
1. an owner who leaves: the confirmation must say to give the owner role
   first. test in task 4 (`an_owner_sees_the_leave_hint`).
1. a reader or member must see no admin control at all, even through keys.
   test in task 1 (`a_reader_sees_only_members_and_leave`).
1. a long or hostile alias or own name (bidi, very long): it must not break
   the row. test in task 1 (`a_member_row_cleans_its_names`).
1. an empty alias field removes the alias (`AliasOf(id, None)`). test in
   task 2 (`an_empty_alias_removes_it`).

---

### Task 1: member and section models

**Files:**

- Create: `crates/im-gui/src/model/members.rs`
- Modify: `crates/im-gui/src/model/mod.rs`

**Interfaces:**

- Produces:
  - `pub struct MemberRow { pub id: MemberId, pub title: String, pub hint: Option<String>, pub role: Role, pub verified: bool, pub own: bool }`;
    `title` is the alias, else the local name; `hint` is
    `member_hint(own_name, clash)`.
  - `pub fn member_rows(chat: &ChatView) -> Vec<MemberRow>`: the own member
    first, then by role (owner, admin, member, reader), then by title.
  - `pub struct Sections { pub invite: bool, pub requests: bool, pub title: bool, pub admin_rights: bool }`
    and `pub fn sections(chat: &ChatView) -> Sections` (members, my name,
    and leave always show).
  - `pub enum MemberAction { Verify, SetAlias, Role(Role), Remove }` with
    `fn label(self) -> &'static str` ("Verify", "Set Alias", "Make Owner",
    "Make Admin", "Make Member", "Make Reader", "Remove");
    `pub fn member_menu(chat: &ChatView, row: &MemberRow) -> Vec<MemberAction>`:
    no role item for the current role; the own member gets an empty `Vec`.
  - `pub fn role_label(role: Role) -> &'static str` ("owner", "admin",
    "member", "reader").

- [ ] **Step 1: write the failing tests** in the module:
  - `a_reader_sees_only_members_and_leave`: rights `Rights(0)`, role
    reader: each field of `sections` is false.
  - `an_owner_sees_each_section`: role owner, rights `Rights::ALL`: each
    field true.
  - `an_admin_with_invite_sees_invites_but_not_admin_rights`.
  - `a_member_row_uses_the_alias_and_the_hint`: alias "Bo", name
    "koala-giraffe", own name "Bob", clash: title "Bo", hint "(Bob!)".
  - `a_member_row_cleans_its_names`: alias with `\u{202e}` gives a space in
    its place.
  - `the_own_member_comes_first_and_has_no_menu`.
  - `the_menu_follows_the_rights`: with `GRANT` and `REMOVE` the menu of an
    admin is
    `[Verify, SetAlias, Role(Owner), Role(Member), Role(Reader), Remove]`;
    with `Rights(0)` it is `[Verify, SetAlias]`; a verified member still
    has Verify.

- [ ] **Step 2: run, expect fail:**
      `cargo test -q -p im-gui --lib members 2>&1 | tail -n 30`.

- [ ] **Step 3: implement the module.**

- [ ] **Step 4: run, expect pass.**

- [ ] **Step 5: commit**
      `feat: add the member and section models of im-gui groups`.

### Task 2: members section, member menu, alias sheet

**Files:**

- Create: `crates/im-gui/src/views/group_info.rs`
- Modify: `crates/im-gui/src/views/info.rs` (the group part moves to
  `group_info.rs`), `crates/im-gui/src/views/mod.rs` (`action_name` for the
  new actions), `crates/im-gui/src/views/shell_keys.rs` (member list keys
  while the info panel has the focus)

**Interfaces:**

- Consumes: `member_rows`, `member_menu`, `role_label`, `popup`,
  `MenuEntry`, `perform_in`.
- Produces: in `InfoPanel`: `pub(crate) member_cursor: Option<usize>`,
  `pub(crate) fn open_member_menu(&mut self, id: MemberId, at: Point<Pixels>, window, cx)`,
  `pub(crate) alias_for: Option<MemberId>` with a field
  `alias: Entity<InputState>`,
  `pub(crate) confirm_remove: Option<MemberId>`.
- `action_name` adds `ShowVerifyMember`, `SetRoleOf <role>`,
  `RemoveMember`, `AliasOf <text>`, `Invite`, `Link`, `Revoke n`,
  `Approve n`, `Reject n`, `Title t`, `Rights`, `Leave`.

- [ ] **Step 1: write the failing tests** (GPUI, a group with the own member as
  owner and two others):
  - `the_member_list_shows_each_member` (row selectors `member-0` …).
  - `a_right_click_on_a_member_opens_its_menu`.
  - `make_admin_performs_set_role_of`.
  - `remove_waits_for_the_confirmation` (then `RemoveMember`).
  - `set_alias_performs_alias_of` and `an_empty_alias_removes_it`
    (`AliasOf <id> ""`).
  - `a_menu_of_a_gone_member_does_nothing`: the member leaves the snapshot
    while the menu is open; the choice performs nothing.
- [ ] **Step 2: run, expect fail.**
- [ ] **Step 3: implement.** Up and Down move `member_cursor` while the
      info panel has the focus; Enter and Shift-F10 open the menu under the
      row; Esc closes the alias sheet or the confirmation.
- [ ] **Step 4: run, expect pass.**
- [ ] **Step 5: commit** `feat: show the members of a group in im-gui`.

### Task 3: invite, invitations, requests

**Files:**

- Modify: `crates/im-gui/src/views/group_info.rs`,
  `crates/im-gui/src/model/header.rs` (request count in the subtitle)

**Interfaces:**

- Consumes: `sections`, `Action::{Invite, Link, Revoke, Approve, Reject}`;
  the existing invitation sheet of `NewChat` shows the code of
  `Panel::Invitation`.
- Produces: `Subtitle::Members` text gets " · N requests" when
  `chat.requests` is not empty and the own rights have `INVITE`.

- [ ] **Step 1: write the failing tests:**
  - `invite_performs_invite`.
  - `the_link_form_performs_link`: uses 5, days 7, approval on gives
    `Link 5 7 true`; bad numbers keep the sheet open with a hint.
  - `revoke_sends_the_place_of_the_row` (`Revoke 2` for the second).
  - `approve_and_reject_send_the_place_of_the_row`.
  - `the_header_counts_the_requests` (model test in `header.rs`).
- [ ] **Step 2: run, expect fail.**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run, expect pass.**
- [ ] **Step 5: commit**
      `feat: invite and manage requests of a group in im-gui`.

### Task 4: title, admin rights, leave

**Files:**

- Modify: `crates/im-gui/src/views/group_info.rs`

**Interfaces:**

- Consumes: `Action::{Title, Rights, Leave}`; rights bits from
  `im_core::group::Rights`.

- [ ] **Step 1: write the failing tests:**
  - `the_title_field_performs_title`.
  - `a_check_box_changes_one_admin_right`: unchecking `INVITE` performs
    `Rights` with `[(false, Rights::INVITE)]`.
  - `leave_waits_for_the_confirmation`.
  - `an_owner_sees_the_leave_hint`: the confirmation text of an owner has
    "Give the owner role to another member first".
- [ ] **Step 2: run, expect fail.**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run, expect pass.**
- [ ] **Step 5: commit**
      `feat: group title, admin rights, and leave in im-gui`.

### Task 5: stand run and documents

**Files:**

- Modify: `README.md` (the group info of `im-gui`),
  `docs/evidence/gui-manual-check.md` (one check: the group info of an
  owner, an admin, and a reader)

- [ ] **Step 1: run the stand** (`scratchpad/demo` and `scratchpad/shots`)
      with alice as owner of "Team Alpha"; shoot the info panel, the member
      menu, and a request. read each image.
- [ ] **Step 2: run** `cargo test -q --workspace` and the terminal proof;
      expect all pass.
- [ ] **Step 3: update the documents;** `markdownlint` gives no output.
- [ ] **Step 4: commit** `docs: describe the group info of im-gui`.

## links and references

- [group admission plan]

[group admission plan]: 2026-11-08-group-admission.md

- [spec](../specs/2026-11-07-gui-macos-design.md)
- [redesign spec](../specs/2026-11-08-gui-redesign-design.md)
