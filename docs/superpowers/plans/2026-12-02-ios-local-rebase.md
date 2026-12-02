# iOS local rebase onto master

## scope

owner request on 2026-12-02: rebase the iOS branch onto the local master;
the remote server is unavailable. no fetch, push, or merge is part of this
work. the local master tip is `892148a`.

the working tree was clean. the original iOS tip was `dcb295d`; a local
backup branch, `backup/ios-client-before-rebase-20261202`, preserves it.
all 48 iOS commits were replayed. master remains unchanged and is now an
ancestor of the iOS branch. installation records keep their original source
hashes: they describe builds delivered before the rebase.

## integration decisions

- preserve master's read-marker flush after `LastChat`, with iOS's optional
  last-chat value for return to the chat list.
- preserve the quit deadline, Saved messages guard, and iOS Info animation.
- retain the history retry action with the shared phone-sized control.
- update the final send-refusal path through `Messages::entry_mut`; this
  preserves shared history and tracks the chunk that must be saved.
- retain both the own-data and separate push-relay threat-model sections,
  the history storage description, and each branch's module map and plans.
- add the missing iOS entry for master's Saved messages feature. preserve
  Saved messages at the top of the GUI lists, and consume the successful
  open in the requesting window once, including on the narrow layout.

the last three Saved messages projection failures were reproduced by tests
before fixing them: missing phone action, Saved messages sorted below newer
chats, and a successful worker reply leaving the list open. the tests
passed after the corrections. the no-access case and secondary window
attribution also have tests.

## verification

- all workspace test targets compiled with `--locked --offline --no-run`.
- 261 app tests, 399 GUI tests, and 170 terminal tests passed. one GUI test
  remained ignored.
- all 20 active real-TLS tests passed; the timing benchmark stayed ignored.
- 9 shared-history and 3 sync unit tests passed. the access-grant and
  read-before-quit own-device evidence tests each passed on local test
  services.
- the final iOS simulator build passed with cached dependencies only.
- formatting and whitespace checks passed. a full workspace runtime or
  coverage run was not repeated; the affected caller suites were run.

this brings the local master's own-data, history, and Saved messages work
into the iOS branch. release scenarios 7-9 use those paths; this rebase
does not change release scope or any live mark. no physical-device build
was installed and no external service was used to verify the new base.

## links and references

- [feature map](../../features.md)
- [release](../../release.md)
- [iOS client](../../ios.md)
