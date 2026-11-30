# iOS smart dash replacement

## owner report and cause

on the installed phone, `--` still produced `-—`. the previous helper tests
accepted an already-replaced string; they did not test the incoming UIKit
edit. no exact keyboard-driven simulator check had run.

UIKit selects the earlier hyphen before inserting the em dash. `begin_edit`
synchronized the GPUI caret into UIKit and cleared this selection. the
result was an append. projection must depend on whether authoritative GPUI
state changed, not on a native edit starting.

removing synchronous projection exposed a second case in review: GPUI Left
and native insertion in one action used the old native caret. that case
failed as `abX` instead of `aXb`. the final bridge retains only the last
focused field, text fingerprint, and selection. it projects changed GPUI
state immediately and preserves provisional UIKit state otherwise. it
invalidates this record on native reset or replacement.

## change and regression

- preserve incoming UIKit text and selection when GPUI is unchanged.
- project changed GPUI focus, text, or caret before native input; keep the
  deferred callback too. discard state when the native view resets.
- use an isolated Textarea with the prepared production mobile backend.
  compare its GPUI text and UIKit text with a normal native UITextView.
- tap the software `-`, `-`, and Space keys. `typeText` bypasses smart
  substitution even in the native reference and is insufficient here.
- test an explicit native selection followed by insertion too.
- retain standalone edit/IME tests. run the new native keyboard suite and
  simulator build. the existing native adapter host models a scratch buffer
  and does not consume this backend, so it is not proof of the changed
  boundary. do not repeat the slow core workspace suite for this
  native-only correction.

## state and limits

the native repro failed on smart dashes and explicit replacement before the
correction and passed afterward. the immediate-caret regression also failed
before the state guard and passed afterward. the permanent native suite
passes all five tests with the production backend. five standalone edit/IME
regressions pass. production simulator build passes. physical-device
recheck remains pending. no protocol or storage change; release 0.1 scope
and live marks stay unchanged.

## links and references

- [preparation](../../../apps/ios/prepare.py)
- [native keyboard tests](../../../apps/ios/tests/keyboard/)
- [runner](../../../apps/ios/test-keyboard.sh)
- [iOS guide](../../../apps/ios/AGENTS.md)
