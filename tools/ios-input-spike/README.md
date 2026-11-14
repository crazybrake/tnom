# iOS input probe

this is a throwaway experiment approved on 2026-11-14. it checks whether
the `gpui-component` textarea used by `im-gui` works well enough on a
phone. it is not the iOS messenger and does not decide its architecture.

## scope

- Rust UI with `Textarea` and `TextareaState` 0.9.0, as in `im-gui`.
- a small Objective-C host starts UIKit and forwards lifecycle events.
- a local send button copies the field to a preview and clears it.
- buttons show the keyboard, select all, copy, paste, and load a fixture.
- the fixture has Russian, Hebrew, mixed directions, and compound emoji.
- byte, Unicode scalar, and UTF-16 counts help inspect changes. they are
  not grapheme counts and are not proof of correct editing.
- no profiles, network, APNs, or disk storage. clipboard buttons write
  to the system clipboard. use only disposable test text.

## build and run

requires macOS, Xcode with an iOS Simulator runtime, Rust, Python 3, and
XcodeGen. this build targets an Apple Silicon simulator, not a signed
physical iPhone app. no Apple account or push credentials are needed.

from the repository root:

```sh
# Build the Rust UI and package it for an arm64 iOS Simulator.
bash tools/ios-input-spike/build.sh
# Open a simulator in Xcode, then install and run the probe there.
bash tools/ios-input-spike/run.sh
```

`build.sh` takes no arguments. it builds Debug for
`aarch64-apple-ios-sim`, with iOS 17.0 as the minimum version. with rustup,
it installs that target. with Homebrew Rust and rust-src, it builds the
standard library with a command-local `RUSTC_BOOTSTRAP=1` override.

`run.sh` takes one optional simulator ID. the default is `booted`. for
example, `bash tools/ios-input-spike/run.sh SIMULATOR-UUID` selects one
existing device shown by `xcrun simctl list devices available`.

## dependency experiment

`prepare.py` fetches GPUI Mobile at this revision:

```text
7548ebc4b24f00494af9976af8852c7163ded9ce
```

the backend pins GPUI 0.3.10. the probe changes its GPUI dependencies to
0.3.11 to match `im-gui` and removes forwarding to the vendor-only
`offscreen` feature, which this probe does not use. these changes live
only in the ignored `upstream/` checkout. one renderer constructor also
receives its new configuration argument. camera and video modules must
be enabled because the backend references them without feature guards;
the probe does not call them. input code is not patched.
the mobile source has input logging calls at info level. the probe
filters these out and enables only warning and error diagnostics, plus
two startup markers. it does not log the field from its own UI code.

the source checkout, Cargo output, Xcode project, and app are ignored.
the main workspace and its dependency versions do not change.

## checks

checked on 2026-11-14 with Xcode 27.2, Homebrew Rust 1.99.1, and an
arm64 iPhone 17 Pro simulator running iOS 26.4.1. the Rust static library
and Xcode app built successfully. first launch took about 40 seconds to
show the UI; this is an observation, not a measured startup benchmark.
typing checks used individual keys on the screen keyboard.

| check | method | result |
| --- | --- | --- |
| typing | English, Russian, and Hebrew keyboard keys | passed |
| mixed directions | paste Hebrew, digits, English fixture | exact match |
| emoji deletion | delete combining mark and flag parts | issue below |
| held Backspace | hold delete for about 1.8 seconds | repeated |
| insertion | tap inside a Russian word and insert | passed |
| touch selection | long press, drag handle, replace text | passed |
| clipboard | copy sample, paste, compare full string | exact match |
| line breaks | press Return; insert a line, not send | passed |
| local send | Hebrew preview; clear input after send | passed |
| suggestions | choose Russian completion | issue below |
| keyboard | show and hide; retain input | passed |
| rotation | inspect landscape layout | not checked |
| lifecycle | switch away and return | not verified |
| IME | Chinese or Japanese composition | not checked |

the copied fixture matched all 103 UTF-8 bytes, 53 Unicode scalars, and
61 UTF-16 units. this is exact string equality in the probe, not just a
visual comparison. Hebrew `שלום` followed by a space, entered through
keyboard taps, produced 9 bytes and 5 scalars. local send showed the word
and cleared the input.

observed issues:

- choosing the Russian suggestion `приветствую` after typing `привет`
  kept the original word and added a space. observed once; the cause and
  behavior with other suggestions still need investigation.
- Backspace removed the combining accent from `e\u0301` separately.
  further deletes split the flag into a single regional indicator.
  editing stays valid Unicode, but does not preserve grapheme clusters.
  family and skin-tone deletion were not checked separately.
- the fixed probe layout lets the keyboard cover the local send button.
  hide the keyboard to use it. a client needs keyboard-aware layout.

long press showed a cut/copy/paste/select-all menu and two drag handles.
dragging a handle changed the selected range; typing replaced it. this
does not establish native UIKit menu behavior or VoiceOver support.
the host accessibility tree exposed the GPUI surface as a group, without
individual probe controls; accessibility remains unverified.

the explicit select/copy/paste buttons test GPUI actions. they do not
by themselves prove that touch editing works.
autocorrection is disabled by the pinned backend and is not enabled by
this probe. physical keyboard and real-device behavior need separate
checks before choosing GPUI for the client.

the probe supports keeping GPUI as a candidate. it does not establish
production readiness: suggestion replacement, grapheme deletion, IME,
accessibility, keyboard layout, and device checks remain open. no input
fix is included; the UI architecture decision is still open.

## links and references

- [feature map](../../docs/features.md)
- [APNs follow-up](../../docs/backlog.md#ios-push-notifications)
- [macOS composer](../../crates/im-gui/src/views/composer.rs)
- [GPUI Mobile](https://github.com/longbridge/gpui-mobile)
