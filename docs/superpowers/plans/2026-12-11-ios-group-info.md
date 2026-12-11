# native group Info plan

execution: inline, following the accepted direct Info step.

## tasks

- [x] add a group subject with named `group_info_` Rust regressions in
      [the session](../../../crates/im-gui/src/views/root/participant.rs)
      and its new group module. reuse existing app actions and permission
      helpers.
- [x] route group headers and Info actions through native navigation;
  retain the direct route and existing member source paths.
- [x] add native group root, forms, paged lists, invitations, and rights;
  reuse native participant child pages. add group fixture UI checks.
- [x] run the affected GUI tests and native fixture. update README, feature
      map, iOS, architecture, code map, defects, and stage status.
- [x] review the final diff, build/sign/install in place without launch.

## checks

the branch's one full workspace run is the preceding direct Info run; this
follow-on changes the same GUI/native boundary. run its new and changed GUI
modules and native checks after implementation. do not repeat unrelated
slow core tests without a failure or a new shared-core change. no merge or
push is authorized for this follow-on.

## results

- Rust GUI: 466 passed, one ignored. group regressions: six passed.
- app unit tests: 72 passed; state integration tests: 146 passed, including
  five output-binding cases. terminal keys: 22 passed; screen: 74 passed.
- native fixture: initial 19 tests had 17 passes, one hardware-keyboard
  skip, and one missing request-handler failure. the handler was fixed.
  four focused final cases passed: requests/rights, member return, links,
  and the added cancelled-swipe case. combined coverage: 19 passed and one
  hardware-keyboard skip across 20 cases.
- review found two presentation-lifecycle issues. output now binds to a
  caller token, view, and chat, hiding dismissed late results; cleanup runs
  after a completed native pop. repeat review found no material issue.
- signed device build succeeded. installation and owner acceptance are
  tracked separately from these automated results. the signed group update
  was installed in place without launch. the owner accepted group Info on
  iPhone; a physical-keyboard check remains pending.

## links and references

- [design](../specs/2026-12-11-ios-group-info-design.md)
- [preceding step](2026-12-11-ios-direct-info.md)
