# testing

## status

this document tells how the project is tested, how to run the tests, and
how much of the code the tests reach. the coverage below is of 2026-11-21,
branch `feat/gateways-d` (stage D), on macOS: 1478 tests passed, none
failed.

## kinds of tests

- unit tests: in each source file, in a `#[cfg(test)]` module. they check
  one module, with no network and no real server.
- crate tests: `crates/*/tests/`, one file for each area of a crate. for
  example, [`crates/im-core/tests/group_rules.rs`][group-rules] checks the
  rules of a group commit.
- tests across crates: [`crates/im-evidence/tests/`][evidence]. they start
  a real server on a loopback port and real client libraries, and check a
  full flow: a direct chat, a group, devices, gateways, access.
- terminal proof: [`scripts/prove_first_chat.py`][proof] starts `imd` and
  two `im` clients in pseudo-terminals and checks what a person sees. a
  full run ends with `PASS first_chat_complete`.
- GUI: the model of `im-gui` has unit tests, and
  [`crates/im-gui/tests/`][gui-tests] checks the bridge and the fonts. the
  checks with a person are in the [GUI manual check][gui-manual] and the
  [GUI stand][gui-stand].
- Linux: [`tests/linux/Dockerfile`][linux] gives a Linux image that runs
  the terminal proof on Linux binaries. on Linux, `cargo test` skips the
  `im-gui` tests. the last Linux run was at the first-chat stage
  (2026-10-30: 119 tests, 81 PTY checks, see the
  [terminal evidence](docs/evidence/03-first-chat.md#linux-reproduction));
  the later stages are not checked on Linux yet.

the [feature map](docs/features.md) names the tests of each feature.

## run the tests

one test by its name:

```sh
cargo test -q -p im-core --test group_rules an_empty_commit_is_refused
cargo test -q -p im-app --lib history
```

the full workspace (some minutes; on a Mac keep it awake):

```sh
caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30
```

some tests start local TCP listeners and need permission to bind loopback
sockets. the ignored `crash_child` test is a helper that the crash tests
start as a child process.

the rules for contributors and agents (which tests to run for a change, and
when the full workspace runs) are in [AGENTS.md](AGENTS.md#tests).

## coverage

coverage is the part of the code lines that the tests execute. it is
measured with [cargo-llvm-cov] over all tests of the workspace. the
terminal proof and the manual GUI checks are not in this number.

| crate | lines | covered |
| --- | ---: | ---: |
| `im-wire` | 781 | 95.9% |
| `im-token` | 395 | 95.9% |
| `im-core` | 15526 | 93.5% |
| `im-net` | 586 | 88.7% |
| `im-app` | 2916 | 87.9% |
| `im-gui` | 12786 | 87.1% |
| `im-tui` | 3246 | 81.8% |
| `im-cli` | 179 | 81.6% |
| `im-server` | 2517 | 81.2% |
| workspace | 38938 | 89.1% |

the line count includes the unit test modules in the source files, so the
number for the product code alone is a little lower. the least covered
files are the Keychain code of the GUI
([`platform/macos.rs`](crates/im-gui/src/platform/macos.rs), 0%), the start
code of `im-gui` (17%) and of `imd` (35%), the worker thread
([`worker.rs`](crates/im-app/src/worker.rs), 62%), and the event loop of
the terminal ([`app.rs`](crates/im-tui/src/app.rs), 63%). the terminal
proof and the manual checks cover a part of them.

measure it again:

```sh
cargo install cargo-llvm-cov --locked
caffeinate -i cargo llvm-cov --locked --workspace --summary-only
```

with Rust from rustup, first run `rustup component add llvm-tools-preview`.
with Rust from Homebrew (no rustup), point the tool to the LLVM of
Homebrew:

```sh
export LLVM_COV=/opt/homebrew/opt/llvm/bin/llvm-cov
export LLVM_PROFDATA=/opt/homebrew/opt/llvm/bin/llvm-profdata
```

the measured build goes to `target/llvm-cov-target` and takes some GB;
`cargo llvm-cov clean --workspace` removes it.

## links and references

- [README](README.md)
- [project instructions](AGENTS.md)
- [feature map](docs/features.md)
- [cargo-llvm-cov]

[group-rules]: crates/im-core/tests/group_rules.rs
[evidence]: crates/im-evidence/tests/
[proof]: scripts/prove_first_chat.py
[gui-tests]: crates/im-gui/tests/
[gui-manual]: docs/evidence/gui-manual-check.md
[gui-stand]: tools/gui-stand/README.md
[linux]: tests/linux/Dockerfile
[cargo-llvm-cov]: https://github.com/taiki-e/cargo-llvm-cov
