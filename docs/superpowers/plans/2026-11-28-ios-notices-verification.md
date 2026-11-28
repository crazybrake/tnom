# iOS notices and verification repair plan

> implementation: use `superpowers:executing-plans` task by task.

**goal:** show a usable verification sheet and phone-appropriate new-chat
notices.

**architecture:** retain the shared notice and its existing terminal-only
hint. close the participant card when its Verify action opens the
verification sheet. use the existing full-window deferred sheet
presentation for verification.

**stack:** Rust, GPUI, the shared application state.

**requirements:** [live defects](../../../BUGS.md). the owner requested iOS
repairs on 2026-11-28.

## constraints

- preserve terminal keyboard hints through `Notice::hint`.
- preserve the chat Info page when verification closes.
- keep both touch controls and Esc available.
- keep popup placement experiments and chat list changes separate.
- release scenarios 4 and 5 are affected; keep their live marks unchanged.

## tasks

- [x] strengthen `a_new_chat_gives_a_notice_and_a_lasting_mark` in
      [state tests](../../../crates/im-app/tests/state.rs): the notice has
      only the new-chat text; its hint has Ctrl-O. run this named test and
      observe failure.
- [x] move the shortcut to the hint in
      [application state](../../../crates/im-app/src/state.rs). run the
      state test file and the affected terminal view tests.
- [x] add `phone_member_verification_replaces_the_member_sheet` in
      [shell tests](../../../crates/im-gui/src/views/shell.rs). open a
      participant from Info and choose Verify; assert the participant card
      is gone and Esc closes verification while Info remains open. observe
      failure.
- [x] repair the participant transition in
      [group Info](../../../crates/im-gui/src/views/group_info.rs) and use
      the existing full-window sheet layer in
      [verification](../../../crates/im-gui/src/views/verify.rs). test
      touch activation on the verification sheet.
- [x] run the changed GUI modules and the shell test module, format Rust
      and Markdown, and check the diff. do not repeat the full workspace
      run already completed for this branch without a new shared-state
      concern.
- [x] update README, the feature map, iOS notes, the defect list, and the
      backlog. record automated checks separately from live device results.

## verification

- application state: 128 tests passed.
- GUI shell: 77 tests passed; group Info: 30; Info: seven; keyboard: one.
- terminal view: four tests passed.
- iOS simulator build passed. Clippy for `im-app` and `im-gui`, Rust
  formatting, Markdown checks, and the diff check passed.
- both original regressions failed before repair. the Settings path also
  reproduced the Esc ordering defect before its repair. touch Cancel and
  Esc now pass in the GPUI fixture.
- the full workspace and native input suite were not repeated for this
  repair. there is no new physical-device result.

## links and references

- [stage status](../README.md)
- [iOS client](../../ios.md)
