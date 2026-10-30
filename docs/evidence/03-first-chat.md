# independent ncurses chat evidence

## status

the reviewed candidate was commit `e7f7034`. it passed 98 workspace tests
on macOS and Linux and 63 native PTY checks. its Linux PTY run failed at
`alice_chat_ready`; that result is not counted as a Linux process proof.

after the independent review fixes, the native workspace passes 119 tests
with no failures. one ignored entry is the crash-child helper launched
explicitly by its parent tests. formatting and clippy with denied warnings
pass. both expanded post-fix platform proofs remain completion gates.
this report is not a completion claim until those results are recorded.

## process proof

the runner starts the real `im-server` executable and two independent
`im-tui` executables under separate controlling PTYs. each client has its
own encrypted profile. the terminal library is native ncurses, not an
ANSI-only mock. the test uses real TCP and pinned TLS connections.

all setup and conversation actions use visible UI prompts and keys. the
runner has no test-only shortcut for identity verification or chat setup.
it compares both actual generated identity codes in memory and confirms
the displayed values through the UI.

the scenario covers:

- server setup, masked password entry, and private enrollment display.
- separate client setup with masked passwords and enrollment input.
- invitation creation, exact copy, import, and selected-chat entry.
- initially unverified peers and distinct setup, connection, and delivery
  status displays.
- actual bidirectional Unicode text, server acceptance while the peer
  is stopped, and authenticated peer receipt after it resumes.
- independent code comparison and explicit confirmation on both clients.
- a narrow verification view that refuses partial-code confirmation.
- resizing while composing a nonempty Unicode draft, then restoring the
  terminal and preserving the full draft.
- hostile plain text with wrapped fake status phrases, immutable sender
  attribution, and key-driven access to long-message heads and tails.
- queued quit during a stopped server, bounded by the sync deadline.
- normal client exit, encrypted-profile reopen, saved history, verified
  identity, drafts, and no duplicate visible messages.
- server restart with the same address and certificate pin and without
  routine enrollment disclosure.
- offline local history, reconnection, and new messages after restart.
- abrupt client termination followed by history and draft recovery.
- synthetic marker scans after normal and abrupt exits and at cleanup.

terminal screens and generated secrets remain in process memory. report
output contains named assertions, counters, and platform information.
the runner removes its temporary profiles after scanning them. it does
not save private terminal recordings.

## native reproduction

from the repository root, with the native dependencies from the README:

```sh
TERM=xterm cargo build --locked --workspace
TERM=xterm cargo test --locked --workspace
cargo fmt --all --check
TERM=xterm cargo clippy --locked --workspace --all-targets -- -D warnings
python3 -m venv .cache/pty-venv
.cache/pty-venv/bin/pip install -r scripts/requirements-pty.txt
.cache/pty-venv/bin/python scripts/prove_first_chat.py
```

the observed runs used an already-populated Cargo cache with `--offline`.
the actual cache location was `/private/tmp/im-cargo-home` on macOS.
socket tests and the runner needed execution outside the sandbox's
loopback restriction. this is an execution-environment requirement,
not an alternative protocol implementation.

## Linux reproduction

the Dockerfile pins the Rust 1.99.1 bookworm base image by digest and
installs native ncurses development files and the PTY runner packages.
use a running local Docker engine:

```sh
docker build -f tests/linux/Dockerfile -t im-first-chat-linux .
docker run --rm \
  -v "$PWD:/src:ro" \
  -v im-first-chat-cargo:/cargo \
  -v im-first-chat-target:/target \
  im-first-chat-linux \
  sh -ec '
    cargo build --locked --workspace
    cargo test --locked --workspace
  '
docker run --rm \
  -v "$PWD:/src:ro" \
  -v im-first-chat-cargo:/cargo \
  -v im-first-chat-target:/target \
  im-first-chat-linux
```

the source mount is read-only; Cargo cache and compiled Linux executables
use separate named volumes. the final command uses the image's default
runner command and the actual Linux binaries in `/target/debug`.

## observed environment

- native: Darwin 25.6.0 arm64, Homebrew Rust 1.99.1. the actual terminal
  executable links `/usr/lib/libncurses.5.4.dylib`.
- Linux: Debian 12 bookworm, Linux 6.8.0-90-generic aarch64, Rust 1.99.1,
  ncursesw 6.4.20221231. the actual Linux executable links
  `libncursesw.so.6` and `libtinfo.so.6`.
- the Linux environment's `/proc/swaps` reported zero entries, zero
  configured size, and zero usage. the earlier native checks reported
  FileVault enabled and encrypted swap.

these are observations of the test environments, not promises about an
arbitrary installation. the applications disable core dumps. no host
security setting was changed as part of the proof.

## remaining audit

- record final-code native and Linux suite and PTY results.
- record the independent review, regression fixes, and deferred findings.
- map all three requested steps to their committed evidence.

the proof does not cover real power loss, hostile whole-profile rollback,
arbitrary OS dumps, terminal recording, hibernation, or deployment volume
security. Tor, graphical clients, larger group UI, and the later expanded
delivery fault campaign remain outside this first-chat goal.

## links and references

- [repeatable PTY runner](../../scripts/prove_first_chat.py)
- [runner dependencies](../../scripts/requirements-pty.txt)
- [Linux environment](../../tests/linux/Dockerfile)
- [native UI tests](../../crates/im-tui/tests/view.rs)
- [client and TLS evidence](client.md)
- [storage evidence](02-storage.md)
- [service evidence](service.md)
- [README](../../README.md)
- [implementation plan][plan]
- [approved design][design]
- [independent review and fixes](review.md)

[plan]: ../superpowers/plans/2026-10-30-first-chat.md
[design]: ../superpowers/specs/2026-10-30-first-chat-design.md
