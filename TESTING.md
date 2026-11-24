# testing

## status

this document tells how the project is tested, how to run the tests, and
how much of the code the tests reach. the coverage below is of 2026-11-21,
branch `feat/gateways-d` (stage D), on macOS (1478 tests passed, none
failed) and on Linux x86_64 (all tests passed).

## kinds of tests

- unit tests: in each source file, in a `#[cfg(test)]` module. they check
  one module, with no network and no real server.
- crate tests: `crates/*/tests/`, one file for each area of a crate. for
  example, [`crates/im-core/tests/group_rules.rs`][group-rules] checks the
  rules of a group commit.
- tests across crates: [`crates/im-evidence/tests/`][evidence]. they start
  a real server on a loopback port and real client libraries, and check a
  full flow: a direct chat, a group, devices, gateways, access.
- terminal proof: [`scripts/prove_first_chat.py`][proof] starts `tnomd` and
  two `tnom` clients in pseudo-terminals and checks what a person sees. a
  full run ends with `PASS first_chat_complete`.
- GUI: the model of `im-gui` has unit tests, and
  [`crates/im-gui/tests/`][gui-tests] checks the bridge and the fonts. the
  checks with a person are in the [GUI manual check][gui-manual] and the
  [GUI stand][gui-stand].
- Linux: [`tests/linux/Dockerfile`][linux] gives a Linux image that runs
  the terminal proof on Linux binaries. on Linux, `cargo test` skips the
  `im-gui` tests. the workspace tests and the coverage run pass on Linux
  (2026-11-21, stage D). the terminal proof ran on Linux last at the
  first-chat stage (2026-10-30, see the
  [terminal evidence](docs/evidence/03-first-chat.md#linux-reproduction)).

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

| crate | macOS aarch64 | Linux x86_64 |
| --- | ---: | ---: |
| `im-wire` | 95.9% | 95.3% |
| `im-token` | 95.9% | 95.9% |
| `im-core` | 93.5% | 93.0% |
| `im-net` | 88.7% | 87.0% |
| `im-app` | 87.9% | 86.9% |
| `im-gui` | 87.1% | stub only |
| `im-tui` | 81.8% | 82.4% |
| `im-cli` | 81.6% | 80.9% |
| `im-server` | 81.2% | 81.3% |
| workspace | 89.1% | 89.8% |
| lines measured | 38938 | 25248 |

the two runs had the same code (no change under `crates/` between them):

| run | commit | system | Rust | tool |
| --- | --- | --- | --- | --- |
| macOS aarch64 | `42bbb26` | macOS 26.7.3 | 1.99.1 (Homebrew) | cargo-llvm-cov 0.9.2 |
| Linux x86_64 | `aff55bc` | Ubuntu 24.04.5 LTS | 1.100.0 (rustup) | cargo-llvm-cov 0.9.2 |

on Linux, `im-gui` is a stub of three lines, so the Linux total has no GUI
code; that is why it has fewer lines.

the line count includes the unit test modules in the source files, so the
number for the product code alone is a little lower. the least covered
files are the Keychain code of the GUI
([`platform/macos.rs`](crates/im-gui/src/platform/macos.rs), 0%), the start
code of `tnom-gui` (17%) and of `tnomd` (35%), the worker thread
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
