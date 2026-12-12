# the composer after a direct peer leaves

## scope

release scenario 4 on `fix/group-first-send`. an expired direct chat is
read-only. keep its history and draft; allow selection and copy of the
draft, but no edits, send request, or code-confirmation sheet. Pending must
keep its existing setup behavior.

the shared app send guard reports a closed chat for Expired, retaining the
draft. native composer teardown remains able to save final text; the
read-only GPUI projection reflects it. no new wire or stored fields,
threads, timers, or network calls.

## checks

1. banner regression fails before the fix: PeerLeft has no ReadOnly.
2. desktop and phone-mode composer tests use real GPUI text controls: enter
   a draft, receive closure, reject editing and sending, then select and
   copy the retained text. native writable snapshots disappear while final
   native cleanup remains accepted.
3. app state checks the closed-chat error and retained draft; pending setup
   still has its previous error and banner.
4. server-backed chat-view evidence checks the retained draft after a real
   peer leave and profile reopen, and no send from the closed chat.
5. run app state, GUI library, chat-view, direct-chat and terminal screen
   tests. finish the four-fix batch with a workspace run, formatting,
   Markdown baseline, local links, and diff review.

## status

implemented at `05d0d77` and reviewed, awaiting the owner. targeted
validation passed: 768 passed, one ignored (154 app state, 502 GUI, 12 chat
views, 24 direct chat, and 76 terminal screen tests). the banner regression
failed before the product change. `im-app` library Clippy and formatting
passed.

all workspace targets were checked: 2276 passed, 16 ignored. the initial
run stopped at a server-process SIGUSR1 test. its helper matched an early
log line before signal registration. test-only fix `d2ffc9a` waits for the
actual async ready line; all 41 process tests then passed. the later server
tests, token/Tor/terminal/wire/load packages, and all doc tests passed on
continuation. already passing targets were not rerun.

Markdown has no new findings against the base; links and the diff passed.
no coverage, full GUI Clippy, app build/install, or physical check ran.

## links and references

- [release](../../release.md)
- [banners](../../../crates/im-gui/src/model/banners.rs)
- [composer](../../../crates/im-gui/src/views/composer.rs)
- [app state](../../../crates/im-app/src/state.rs)
- [chat views](../../../crates/im-evidence/tests/chat_view.rs)
