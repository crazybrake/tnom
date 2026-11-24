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

## links and references

- [GUI redesign spec](../../docs/superpowers/specs/2026-11-08-gui-redesign-design.md)
