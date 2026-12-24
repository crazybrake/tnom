# gui stand

two helper programs for a check of `tnom-gui` with live data. they are not
members of the workspace and build on their own.

- `demo`: starts a real TLS queue server and four profiles (alice, bob,
  carol, dave) in a directory, makes two direct chats, the group "Team
  Alpha" (alice is the owner), messages, and a join request from dave.
  alice quits, so that `tnom-gui` can open her profile; the server, bob,
  carol, and dave keep running. it prints `READY <alice profile>`.
- `shots`: opens the real `tnom-gui` window (`Root`, `Shell`, all views) on
  a profile in a headless GPUI app with the Metal renderer, sends keys, and
  saves a PNG of each step. it needs no screen recording permission. a
  window resize does not relayout in this mode, so open a narrow window at
  its size.

the profile password of the stand is `demo password for im-gui`.

```sh
cd tools/gui-stand/demo && cargo build -q
cd ../shots && cargo build -q
DIR=$(mktemp -d)
../demo/target/debug/gui-demo "$DIR/bed" &   # wait for READY
./target/debug/gui-shots "$DIR/bed/alice" "$DIR/png"
```

edit the key steps at the end of `shots/src/main.rs` for each check.

## iOS peer mode

`gui-demo DIR ios` starts one peer and a local TLS server instead of the
four-profile scene. it prints fresh, disposable server/contact codes for
the simulator's onboarding. do not use this mode with real profiles. the
peer checks the exact text `iOS probe: Привет שלום 👋`, prints a PASS only
on a byte-for-byte match at the recipient, and echoes incoming text. the
normal mode is unchanged when the second argument is omitted.

it also writes a paired, closed encrypted profile in `DIR/phone`, using the
iOS fixture password `582946173029`. digits allow secure-field automation
with different Simulator keyboard languages. import it only into a new
disposable app container. never replace an existing user profile.

```sh
# Use a new directory for this disposable stand.
cargo run --manifest-path tools/gui-stand/demo/Cargo.toml -- \
  /tmp/im-ios ios
```

the iOS stand includes one reachable server and one paused server. stdin
commands `pause` and `resume` control the reachable server;
`settings-probe` sends the incoming Settings fixture message. after the app
closes its profile, verify stored incoming and outgoing bytes with:

```sh
cargo run --manifest-path tools/gui-stand/demo/Cargo.toml -- \
  /tmp/im-ios/phone verify-ios
```

the optional third argument `group` adds a two-member group named
`Name reset fixture`, initially with own name `Fixture name`, and an
offline linked own device with a copied name. this development fixture uses
test hooks only to remove transfer pauses while preparing the profiles. the
peer prints `GROUP_PEER_NAME` when that member's name changes. use a fresh
profile with `testActualHostGroupNameResetPersists` to check clearing by
Delete and by the system clear button, setting another name, and restart.

```sh
cargo run --manifest-path tools/gui-stand/demo/Cargo.toml -- \
  /tmp/im-ios-group ios group
```

the optional stdin command `legacy-peer` closes the peer vault and prints
`LEGACY_PEER_PROFILE` after it is safe for another receiver process to
open. the server keeps running. use a terminal or pipe that keeps stdin
open; never let two clients open the same writable profile at once. a
deployed receiver should continue to show nonempty names. an old reader can
still restore a stale device name on clear; an updated reader must refresh
that cached hint when it opens the profile.

the actual-host checks use a separate disposable Simulator app with a
bundle identifier that starts with `local.im.settings-acceptance`. run
[the host test script](../../apps/ios/test-settings-host.sh) with its
Simulator UUID and fixture bundle identifier. the recovery case waits for
external fixture signals; it is a coordinated acceptance check, not an
unattended unit test. never use a personal profile for these checks.

## links and references

- [GUI redesign spec](../../docs/superpowers/specs/2026-11-08-gui-redesign-design.md)
