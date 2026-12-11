# native direct-chat Info implementation plan

> execution: inline with `superpowers:executing-plans`.

**Goal:** open UIKit Info from the header of an iOS direct chat.
**Architecture:** reuse the token-bound native navigation session; a direct
subject supplies existing chat operations and native page metadata.
**Spec:** [design](../specs/2026-12-11-ios-direct-info-design.md).

## files and tasks

- [x] extend the bound session in
      [the bound session](../../../crates/im-gui/src/views/root/participant.rs),
      with direct content/actions in
      [the direct subject](../../../crates/im-gui/src/views/root/participant/direct.rs).
      first run named `direct_info_` Rust regressions for waiting/ready
      verification, stale chat/code, rename, delete, access, and local
      colors.
- [x] prepare direct-header source tokens in Shell and consume them in
  Root. add `direct_info_header_` routing and lifecycle regressions.
- [x] reuse native profile/edit/verify pages in
      [the UIKit flow](../../../apps/ios/native/Participant.m); add direct
      metadata, server details, deletion wording, and a local palette page.
      add direct Info UI regressions to the existing participant fixture.
- [x] run affected GUI modules and native fixture checks; update README,
  feature map, iOS notes, architecture, code map, and stage state.
- [x] run one full workspace check before final review; resolve material
  review issues, then build/sign/install in place without launch.

## constraints

keep existing chat/member permissions and worker dispatch. do not add
appearance controls to group participant pages. preserve pending setup,
identity-change warnings, exact deletion semantics, read eligibility,
draft, source focus, and prior keyboard state. no merge or push.

## verification

- `direct_info_`: first failed at the old header route; five tests pass
  after implementation, including access revalidation.
- GUI modules: 460 passed, one ignored in the full workspace run.
- workspace: 2139 passed, 14 ignored, no failures. final named direct
  checks: five passed.
- UIKit fixture: 12 passed, one hardware-keyboard skip, one test-query
  failure. the warning query was corrected; its named rerun passed. the
  complete set is 13 passed with one hardware-keyboard skip.
- independent code review found no material defect. no physical keyboard or
  owner live UI check was performed for this change.

## links and references

- [iOS guide](../../../apps/ios/AGENTS.md)
- [iOS behavior](../../ios.md)
