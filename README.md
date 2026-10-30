# im

a Rust proof of concept for a private messenger. the first target is a
wide-character ncurses client for macOS and Linux, with a separate queue
server. native graphical clients for macOS and iPhone come later. Tor
transport is a later step.

the first version uses one permanent identity per client profile.
contacts exchange one-time invitations through another channel. direct
chats use two-member MLS groups. clients compare a shared identity code
through an independent trusted channel before marking a peer verified.

## current status

this project is under development. the design has owner approval.
encrypted storage, real MLS persistence, the queue service, and pinned
TLS have executable tests and recorded evidence.

the terminal client now supports invitations, bidirectional text, durable
history and drafts, delivery receipts, and local identity verification.
macOS and Linux each pass 119 Rust tests and 81 real terminal-process
checks after the independent review fixes. the proof covers complete
32768-byte raw and paced messages, verification, restart, and recovery.
this PoC is not ready for production use.

## components and dependencies

| crate | role |
| --- | --- |
| `im-core` | encrypted profiles, identity, MLS, invitations, client API |
| `im-wire` | bounded frames, requests, replies, and capability types |
| `im-net` | TCP and pinned TLS mailbox adapter |
| `im-server` | encrypted queue service and server executable |
| `im-tui` | ncurses terminal client executable |
| `im-evidence` | integration tests across components |

the main libraries are:

- [OpenMLS] 0.9.2 for MLS, with its SQLite storage provider 0.3.0.
- [rusqlite] 0.37.0 with bundled [SQLCipher] and vendored OpenSSL.
- [rustls] 0.23 for TLS; the client pins the server certificate hash.
- [ncurses-rs] 6.0.1 with wide-character support for the terminal UI.
- Argon2id for password key derivation and XChaCha20-Poly1305 for wrapping
  the random database key.

`Cargo.lock` records the exact dependency graph. SQLCipher and OpenSSL
are built from bundled sources. a separate system SQLCipher or OpenSSL
installation is not required. ncurses is a native system dependency.

## build requirements

- Rust and Cargo; the manifests declare Rust 1.91 or later. native checks
  used Rust 1.99.1. the minimum version has not been independently tested.
- a C compiler, linker, make, Perl, and pkg-config for native dependencies.
- ncurses development headers and libraries with wide-character support.
- a UTF-8 terminal and an installed terminal definition, such as `xterm`.
- network access for the first Cargo dependency download.

### macOS

install the Xcode command line tools if they are missing:

```sh
xcode-select --install
```

with an existing Homebrew installation:

```sh
brew install rust pkg-config
export PATH="$(brew --prefix)/bin:$PATH"
rustc --version
cargo --version
```

the native macOS build uses the ncurses headers and library supplied by
the developer SDK. the observed build platform is Apple Silicon.

### Linux

on Debian or Ubuntu, install the native build dependencies:

```sh
sudo apt-get update
sudo apt-get install build-essential perl pkg-config libncurses-dev
```

install a suitable Rust toolchain using the [Rust installation guide].
for an existing rustup installation, enable the development checks:

```sh
rustup component add rustfmt clippy
```

## build and checks

run these commands from the repository root. set `TERM` during the build
because the ncurses build script generates terminal constants:

```sh
TERM=xterm cargo build --locked --workspace
```

the executables are `target/debug/im-server` and `target/debug/im-tui`.
to build optimized executables in `target/release`:

```sh
TERM=xterm cargo build --locked --release --workspace
```

use `--locked` to keep dependency resolution consistent with `Cargo.lock`.
after downloading the dependencies, add `--offline` to work without
network access. [Cargo build documentation] describes these options.

the full development checks are:

```sh
cargo fmt --all --check
TERM=xterm cargo clippy --locked --workspace --all-targets -- -D warnings
TERM=xterm cargo test --locked --workspace
```

run the storage foundation separately when investigating storage changes:

```sh
TERM=xterm cargo test --locked -p im-core --test foundation
```

some tests start local TCP listeners and need permission to bind loopback
sockets. the ignored `crash_child` test is a helper launched by the parent
crash tests; those tests exercise it with real child processes.

the optional terminal proof runner needs Python 3 and its pinned packages:

```sh
python3 -m venv .cache/pty-venv
.cache/pty-venv/bin/pip install -r scripts/requirements-pty.txt
.cache/pty-venv/bin/python scripts/prove_first_chat.py --probe-burst
```

the runner starts a real server and two ncurses clients in separate PTYs.
its report contains named checks, without raw terminal captures or
generated secrets. a complete run must end with `PASS first_chat_complete`.
the burst option also compares the complete raw-paste message at the
recipient. `--projection-self-test` runs seven terminal-model checks.

## usage

### create and restart a local server

create a private parent directory outside the source tree. leave each
profile directory absent so that the application can create it:

```sh
mkdir -p "$HOME/.local/share/im-poc"
chmod 700 "$HOME/.local/share/im-poc"
./target/debug/im-server \
  --profile "$HOME/.local/share/im-poc/server" \
  --listen 127.0.0.1:7443 --setup
```

enter a profile password of 12 to 1024 bytes at the masked prompt. initial
setup prints `Enrollment:` to the controlling terminal. public output
contains `Pin:` and `Listening:`. give the endpoint, pin, and enrollment
value to each client operator through a trusted channel.

restart with the same profile and address, without `--setup`:

```sh
./target/debug/im-server \
  --profile "$HOME/.local/share/im-poc/server" \
  --listen 127.0.0.1:7443
```

the pin is the SHA-256 hash of the server certificate in DER form.
the stored certificate preserves the pin across restart. using `--setup`
again rotates the enrollment secret. ordinary restart does not display
that secret. the example binds loopback for use on the same machine.

### start terminal clients

open each client in a separate UTF-8 terminal:

```sh
TERM=xterm-256color ./target/debug/im-tui \
  --profile "$HOME/.local/share/im-poc/alice"
```

in another terminal, use a separate profile:

```sh
TERM=xterm-256color ./target/debug/im-tui \
  --profile "$HOME/.local/share/im-poc/bob"
```

the initial UI asks for a password and confirmation, an endpoint such as
`127.0.0.1:7443`, the TLS pin, and the enrollment value. an existing
profile asks for its password. passwords and enrollment input are masked.

the chat workflow is:

1. Alice presses `i` in the chat list and shares the full `im1:` invitation
   with Bob through another channel.
2. Bob presses `n`, enters the invitation, and presses Enter to import it.
3. each person selects the chat and presses Enter to open it.
4. they compare the full identity code through an independent trusted
   channel, then explicitly confirm it in the verification view.
5. they type messages and press Enter to send them.

| view | key | action |
| --- | --- | --- |
| chat list | Up / Down | select a chat |
| chat list | Enter | open the selected chat |
| chat list | `i` / `n` | create / import an invitation |
| chat list | `v` | open identity verification |
| conversation | Enter | send the draft |
| conversation | Ctrl-V | open identity verification |
| conversation | Up / Down, Page Up / Down | scroll complete history |
| verification | Enter or `y` | confirm the displayed code |
| invitation | Up / Down, Page Up / Down | scroll the invitation |
| other views | Esc | return or cancel |
| chat list | `q` | quit |
| any view | Ctrl-C / Ctrl-D | quit |

each displayed history line carries its sender and delivery gutter,
including wrapped lines. `Delivery problem:` shows expiry, permission,
or quota failures separately from connection and verification status.
known expired or rejected routes keep drafts and refuse new sends.
the composer shows its UTF-8 byte count against the 32768-byte limit.

## storage and security scope

client and server profiles use a password-wrapped random database key.
SQLCipher stores application and MLS state in the same database and
transaction. no Apple key-storage service is required. `key.bin` contains
the encrypted key wrapper; `vault.db` and its journal hold encrypted data.
stop all processes that use a profile before copying the entire profile
for backup.

the requirement is that application secrets and message content do not
reach disk in plaintext. the foundation tests scan real profile files
and exercise process crashes. they do not prove protection against all
OS dumps, terminal recordings, hibernation, or hostile profile rollback.

the current resource limits include 128 chats, 256 issued invitations,
1000 unsubmitted outbox entries, and a 16 MiB serialized client record.
invitations expire after 24 hours. write grants and service retention are
limited to seven days; grant renewal is not implemented. a rejected or
expired grant cannot produce a peer-received delivery state.

the service can observe queue traffic and standard MLS header metadata.
peer-code comparison checks identity binding; it is not a guarantee that
no interception or endpoint compromise has occurred. see the threat model
and evidence reports for the exact scope.

## contribution rules

use English with simple technical wording. keep source and Markdown lines
at most 75 characters long. comment blocks normally have at most three
lines; rare comments directly before a function may have up to ten.
update this README when a significant change affects it. follow the
repository instructions for checks and commit messages.

## links and references

- [project overview](PROJECT.md)
- [repository instructions](AGENTS.md)
- [coding style](docs/rules/code.md)
- [Markdown rules](docs/rules/markdown.md)
- [approved first-chat design][design]
- [implementation plan][plan]
- [protocol](docs/protocol.md)
- [storage](docs/storage.md)
- [threat model](docs/threat-model.md)
- [design evidence](docs/evidence/01-design.md)
- [storage evidence](docs/evidence/02-storage.md)
- [service evidence](docs/evidence/service.md)
- [client evidence](docs/evidence/client.md)
- [terminal and platform evidence](docs/evidence/03-first-chat.md)
- [independent review and fixes](docs/evidence/review.md)
- [execution decisions and limits](docs/evidence/decisions.md)
- [OpenMLS]
- [SQLCipher]
- [rusqlite]
- [rustls]
- [ncurses-rs]
- [Rust installation guide]
- [Cargo build documentation]

[design]: docs/superpowers/specs/2026-10-30-first-chat-design.md
[plan]: docs/superpowers/plans/2026-10-30-first-chat.md
[OpenMLS]: https://openmls.tech/
[SQLCipher]: https://www.zetetic.net/sqlcipher/
[rusqlite]: https://github.com/rusqlite/rusqlite
[rustls]: https://rustls.dev/
[ncurses-rs]: https://github.com/jeaye/ncurses-rs
[Rust installation guide]: https://rust-lang.org/tools/install/
[Cargo build documentation]:
  https://doc.rust-lang.org/cargo/commands/cargo-build.html
