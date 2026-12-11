# Native Group Creation Implementation Plan

> **For agentic workers:** use superpowers:executing-plans task by task.

**Goal:** try native group creation with usable server names and invites.

**Architecture:** token-bound UIKit pages reuse the existing participant
navigation bridge. core aliases use a separate encrypted local record. all
commands use explicit gateway IDs and existing group operations.

**Tech Stack:** Rust core/app/GUI and UIKit Objective-C.

**Spec:** [design](../specs/2026-12-11-native-group-creation.md).

## global constraints

keep the previous uncommitted Tor/equal-server changes. do not merge, push,
commit, or install on a phone without the owner's request. do not change
wire types or route by an alias.

## review focus

- an alias must survive reopen without changing routing identity.
- unavailable or removed servers must never cause a fallback.
- repeated Create must not issue a second group request.
- invitation output must stay bound to the created chat and session.
- code shortening must never change clipboard, Share, or QR payloads.

## tasks

- [x] add `Client::set_gateway_alias(id, Option<&str>)` and snapshot alias
  metadata using a separate vault record. add gateway evidence for safe
  names, persistence, removal, unknown IDs, and unchanged identity. add
  app Action/Command plumbing and test the worker result.
- [x] add a token-bound native creation model and UIKit group/server/alias
  pages. reuse explicit creation and existing group invitation actions.
  add focused GUI model tests for failed/duplicate creation and session
  binding; add a disposable native fixture for navigation and fields.
- [x] shorten invitation labels to 12 payload characters at each end;
  retain full copy/share/QR. test full copy and truncated labels.
- [x] update README/features/iOS/storage/code-map/model/architecture and
      the backlog. run affected modules, formatting, one stage workspace
      suite, and native simulator checks; request an independent final
      review. build simulator and device; report phone acceptance
      separately.

## verification

one workspace run finished with 2242 passed, one failed, and 16 ignored.
the failure was the existing Tor retry test's fixed 300 ms status check.
that named test passed alone in 6.02 s; its scheduling assumption is
recorded in the backlog. the workspace was not repeated. the new native
handoff regression passed separately after the workspace run; it proves
creation opens with no active chat and consumes the source token.

the native suite and focused retries passed 24 distinct cases; hardware
Escape remains skipped without a hardware-keyboard test session. an early
legacy alias case was interrupted by an obsolete simulator run; it passed
with exclusive simulator control. the landscape fixture now uses its
existing explicit scene-geometry request. all five creation cases passed,
including alias-save failure/retry, full Copy, offline server blocking,
portrait sharing, and landscape navigation/input. screenshots were
inspected. this is fixture evidence, not physical-device acceptance.

both final production builds passed: arm64 simulator and unsigned arm64
iPhone. final review found one hidden alias-save error; the footer fix and
its focused native test passed, and the reviewer closed the finding. Rust
formatting, Markdown checks, changed-document local links, and the diff
check passed. the iPhone was not updated in this stage. no commit, merge,
or push was made.

## links and references

- [design](../specs/2026-12-11-native-group-creation.md)
