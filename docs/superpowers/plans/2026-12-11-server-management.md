# Server Management Implementation Plan

> **For agentic workers:** use superpowers:executing-plans task by task.

**Goal:** remember a visible server choice and remove unused servers
safely.

**Architecture:** pin-bound server actions through the existing worker;
encrypted local preferences and compatibility reads of legacy aliases.

**Tech Stack:** Rust core/app/GUI and UIKit.

**Spec:** [approved behavior](../specs/2026-12-11-server-management.md).

## constraints and review focus

preserve all earlier uncommitted work and existing profile data. do not
commit, merge, push, or install without the owner's instruction. recheck
server identity and current removal restrictions in the core. retain legacy
profile references through adapters; new native operations carry
fingerprints. a remember acknowledgment must not finish group creation.

## tasks

- [x] add `ServerKey`, key-bound creation/alias/removal methods, and local
  remembered choice. test gateway evidence for persistence, migration,
  protected servers, and stale keys after storage-slot reuse.
- [x] add app actions, worker commands, and independent acknowledgment;
  test native creation model guards and pending group state.
- [x] update UIKit to carry key strings and expose confirmed removal in the
      alias page; run the nine native creation scenarios.
- [x] update matching docs and backlog, run the stage workspace suite,
  obtain final review, and build simulator/device. report live device
  acceptance separately.

## verification

one workspace run finished with 2250 passed, one failed, and 16 ignored.
the known Tor retry status assertion failed at its fixed 300 ms check. the
complete Tor unit module then passed all 18 tests in 6.03 s. no runtime Tor
code changed and the workspace was not repeated. the test scheduling
finding was recorded in the backlog at that point.

all nine native creation scenarios passed with string fingerprints. they
cover remembered choice and replacement, unavailable preference, confirmed
removal and cancel, blocked used server, and the previous creation/alias/
invitation paths. five focused native-model tests passed, including stale
key rejection after a legacy slot is reused and a remember acknowledgment
while creation is pending. the full suite also covers old alias migration
and persistence after reopen.

both production builds passed: arm64 simulator and unsigned arm64 iPhone.
independent review closed the wrong-server finding after key-bound actions
replaced numeric operation bindings. no actionable finding remains. Rust
formatting, changed-document local links, Markdown checks, and diff checks
passed. at that checkpoint, live iPhone acceptance and installation were
pending.

## server editor identity follow-up

the owner reported missing server identity in the alias editor on a live
iPhone. the native page now has a fixed saved name and full endpoint above
a keyboard-aware scrolling table. native navigation, swipe return, and
Escape responder handling remain available.

11 of the first 12 native caller checks passed. the failing landscape field
check exposed missing focus scrolling. after the fix, all three focused
checks passed: portrait identity, landscape identity, and alias save-error
focus retention. screenshots were inspected. both native builds passed.
Rust code did not change and Rust tests were not repeated. hardware Escape
remains a live-keyboard check. independent review closed the responder
finding. the update was signed and installed in place; launch was left to
the owner. the owner accepted the UI and authorized the merge. the fixed
defect was removed from [BUGS.md](../../../BUGS.md) in `422f6cc`.

## master integration

integration `72c2d10` retains master `6ae29ac`, including vanguards and Tor
shutdown ownership. the retry test now gates bootstrap instead of assuming
thread progress within 300 ms; the fixed scheduling finding was removed.
the full workspace passed: 2255 passed, 16 ignored. all 20 Tor unit tests
and six native transport tests passed. iPhone and simulator builds passed.
format and diff checks passed. Clippy still reports the three existing GUI
findings recorded in the
[backlog](../../backlog.md#clippy-fails-on-master-in-im-gui). no new Clippy
finding was reported. the local master merge preserves the checked source
tree; it does not push or install another build.

## links and references

- [design](../specs/2026-12-11-server-management.md)
