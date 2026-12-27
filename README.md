# tnom

<!-- rumdl-disable MD033 -->
<p>
  <img src="crates/im-gui/assets/app-icon.png"
       alt="tnom logo" width="128" height="128">
</p>
<!-- rumdl-enable MD033 -->

tnom, Trust No One Messenger.

new here? read [about tnom](ABOUT.md) for a user introduction.

tnom is a private messenger. its clients and its server are open source,
and anyone can run a server of their own. Telegram keeps its server closed,
and WhatsApp and Facebook Messenger keep both closed. Signal publishes
both, but its apps use only the servers of Signal and need a phone number.
tnom needs no phone number, no e-mail, and no name.

the server needs few resources: with 100 active clients it used at most 84
MiB of memory and one processor core ([load tests](docs/load.md)). it is
one program, `tnomd`, that runs as a service, in Docker, or behind Tor
([tnomd as a service](docs/server-service.md)).

tnom encrypts all that it can: each message end to end with MLS, and each
profile on its device with a key that a password unlocks. the aim is that
neither the people who run a server nor anyone between a person and the
server can read the messages, or learn who talks to whom. people compare a
code of each chat to find a person in the middle. the clients have Tor
built in, which hides where the people and the servers are. the
[threat model](docs/threat-model.md) gives the limits.

## current status

the iOS interface is moving to native screens in stages, starting with
Settings. native navigation, Appearance, Connection, and Devices are
connected. Connection lists servers with status below each name; each
server has its own details, inline Name editing, and Reconnect with visible
progress and an outcome. onion details include a Snowflake switch and
custom bridge input on the same page. the header connection label opens
Connection and returns to its source screen. Appearance separates Theme and
Chat background. native pages keep the selected theme, and status rows
resize with text and system text size. automated integration checks pass;
remaining live checks are tracked in GitHub Issues. see
[the plan](docs/superpowers/plans/2026-12-20-ios-native-settings.md).

iOS message Send uses a system button with standard press feedback and
keeps the message keyboard open. chat-list scrolling reveals a hidden first
search row; the row scrolls with the chats. tapping it activates header
search and opens the keyboard. the owner accepted both on 2026-12-25.
vertical scrolling in a chat row closes its revealed swipe action.

group name changes and removals now use the latest change across your
devices. clearing a name suppresses older copied names. older peers can
still show nonempty names. all own devices need current builds for
consistent ordering; old receivers need a reader update to suppress stale
names on clear. the owner confirmed name reset with new GUI and TUI
receivers on 2026-12-25; broader phone checks remain separate.

the source of tnom is public, and the programs work: a few people use them.
version 0.1.0 has no release tag yet. the details are in other documents:
the [release criteria](docs/release.md), the
[known defects](https://github.com/crazybrake/tnom/issues), and the
[open tasks](docs/backlog.md).

| program | systems |
| --- | --- |
| `tnomd`, the server | Linux, macOS |
| `tnom`, the terminal client | Linux, macOS |
| `tnom-gui`, the macOS client | macOS |
| the iPhone client | iOS 17 or later; build it from the source |

what works: direct chats and groups of up to 300 members with roles,
one-time codes and links with approval, verification of a person, delete
for all, search, more devices for one person (link, the same own data, the
history on a new device, removal), an encrypted backup with a recovery key
of 24 words that brings the history and the chats back after the loss of
all devices (each client shows the return; the live check is open), access
to a server by a voucher or an invitation, and onion servers through Tor
with bridges.

all clients show per-server connection and initial history-transfer status.
shared app workers establish direct and Tor transports independently: a
pending Tor dial does not hold up direct-server confirmation. message RPCs
and profile updates still run on one worker. the iOS client shows
Connecting in its header, with details on tap, and restarts Tor when
returning to a retained open profile. Invite someone uses a full-screen
native page with an explicit server choice, a visible error on failure, and
a plain QR result page. header menus open beside circular ellipsis buttons,
including with larger system text. search replaces the header and ellipsis
in Chats and inside a chat; closing search restores them. iOS group Info
omits forbidden role actions, and saved notes use Delete with an
explanation of the effect on your own devices. see the
[usage reference](docs/usage.md#connection-and-history-status).

### known limitations

- bug reports and acceptance are tracked in
  [GitHub Issues](https://github.com/crazybrake/tnom/issues).

- after a restore, a chat comes back when another member who can write is
  online. a chat that is newer than the backup needs a new invitation. all
  your devices and the other members need the new version for this. with no
  backup, the messages and the chats are gone. see
  [backup and restore](docs/usage.md#backup-and-restore).
- no program is published as a binary: build each one from the source, the
  iPhone client too (it is not in the App Store or TestFlight).
- a new version opens the profiles and the server data of an older one; an
  older client keeps its chats with a newer server.

encrypted storage, real MLS persistence, the log service, and pinned TLS
have executable tests and recorded evidence ([TESTING.md](TESTING.md)).
[docs/usage.md](docs/usage.md) describes each function in full.

## principles

- a profile lives only on its devices, in a database encrypted with a key
  that a password unlocks. messages, names, drafts, and server addresses
  are only in it.
- each chat has its own identity and its own log on the server, so members
  of one chat cannot recognize a person in another chat. direct chats are
  two-member MLS groups.
- people exchange one-time codes (`tnom:`) through another channel, and
  compare a shared identity code through an independent trusted channel
  before they mark a peer verified.
- the server keeps encrypted logs and sees no message content. access to a
  server is anonymous: a voucher of the operator or an invitation of a
  member gives one-use tokens (VOPRF).
- the client pins the certificate of each server and uses TLS 1.3 only. a
  server with an onion address is reached only through Tor.

## build requirements

- Rust and Cargo; the manifests declare Rust 1.91 or later. native checks
  used Rust 1.99.1. the minimum version has not been independently tested.
- a C compiler, linker, make, Perl, and pkg-config for native dependencies.
- a UTF-8 terminal.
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

the observed build platform is Apple Silicon.

for an iPhone development build after local signing setup, run
`make ios-build`, then `make ios-install`. installation uses a private
local target and leaves the app closed. see
[iOS build and run](docs/ios.md#build-and-run).

for `tnom-gui` install Xcode (not only the command line tools) and the
Metal Toolchain, because GPUI builds Metal shaders:

```sh
xcodebuild -downloadComponent MetalToolchain
```

without the Metal Toolchain, no GPUI crate builds. `tnom` and `tnomd` do
not need it. on Linux, `tnom-gui` builds as a stub that prints "tnom-gui
needs macOS".

### Linux

on Debian or Ubuntu, install the native build dependencies:

```sh
sudo apt-get update
sudo apt-get install build-essential perl pkg-config
```

install a suitable Rust toolchain using the [Rust installation guide]. for
an existing rustup installation, enable the development checks:

```sh
rustup component add rustfmt clippy
```

## build and checks

run these commands from the repository root:

```sh
cargo build --locked --workspace
```

the executables are `target/debug/tnomd`, `target/debug/tnom`, and, on
macOS, `target/debug/tnom-gui`. to build optimized executables in
`target/release`:

```sh
cargo build --locked --release --workspace
```

use `--locked` to keep dependency resolution consistent with `Cargo.lock`.
after downloading the dependencies, add `--offline` to work without network
access. [Cargo build documentation] describes these options.

the full development checks are:

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
scripts/check-md.sh
```

GitHub Actions runs these checks on Linux and macOS for each push to
`master` and each pull request, and checks the dependencies with
`cargo deny` each week. no workflow publishes a program: build the programs
from the source. [TESTING.md](TESTING.md#checks-on-github) gives the jobs.
the hook against secrets in a commit needs gitleaks:

```sh
brew install gitleaks
git config core.hooksPath scripts/hooks
```

run the storage foundation separately when investigating storage changes:

```sh
cargo test --locked -p im-core --test foundation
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

the runner starts a real server and two clients in separate PTYs. its
report contains named checks, without raw terminal captures or generated
secrets. a complete run must end with `PASS first_chat_complete`. the burst
option also compares the complete raw-paste message at the recipient.
`--projection-self-test` runs seven terminal-model checks.

## usage

these examples show the main path. [docs/usage.md](docs/usage.md) gives
each command, key, option, and server setting, with its default.

start a server. the first start makes its profile, shows the server code,
and serves. a voucher code gives one person access; stop the server
(Ctrl-C) before you make vouchers, then start it again:

```sh
./target/debug/tnomd --setup
./target/debug/tnomd --voucher 1 --qr
./target/debug/tnomd
```

start a client and paste the voucher code (or the server code) in the
first-start form. use `-p NAME` for another profile. the macOS client takes
the same code:

```sh
./target/debug/tnom
cargo run -p im-gui
```

start a direct chat in `tnom`. give the code to the other person through
another channel, then compare the identity code:

```text
/contact Ann | from the club    the code: y copies it
/join tnom:...                  the other person joins
/verify                         both compare the code, then Enter
```

start a group, invite people, and decide on requests:

```text
/group Team
/invite                         a one-time code
/link uses=10 days=3            a code for several people, with approval
/requests
/approve 1
```

link a new own device: `/device link` shows a link code, and the new device
pastes it in its first-start form. reach an onion server through a bridge
where Tor is blocked: `tnom --snowflake`.

a profile opens in one client at a time. a code is a secret until it is
used: send it through a channel that you trust.

## components and dependencies

| crate | role |
| --- | --- |
| `im-core` | encrypted profiles, identity, MLS, invitations, client API |
| `im-app` | actions, commands, state, and search, with no terminal types |
| `im-gui` | macOS GPUI client; builds only on macOS |
| `im-cli` | common options, logs, exit codes, and password input |
| `im-wire` | bounded frames, requests, replies, and capability types |
| `im-token` | one-use access tokens: VOPRF of RFC 9497, ristretto255 |
| `im-net` | TCP and pinned TLS mailbox adapter |
| `im-server` | encrypted log service and the `tnomd` executable |
| `im-tui` | terminal view and the `tnom` executable |
| `im-evidence` | integration tests across components |

the main libraries are:

- [OpenMLS] 0.9.2 for MLS, with its SQLite storage provider 0.3.0.
- [rusqlite] 0.37.0 with bundled [SQLCipher] and vendored OpenSSL.
- [rustls] 0.23 for TLS; the client pins the server certificate hash.
- [ratatui] and [crossterm] for the terminal UI.
- GPUI and gpui-component (exact versions) for `tnom-gui`.
- Argon2id for password key derivation and XChaCha20-Poly1305 for wrapping
  the random database key.

`Cargo.lock` records the exact dependency graph. SQLCipher and OpenSSL are
built from bundled sources. a separate system SQLCipher or OpenSSL
installation is not required. `.cargo/config.toml` builds SQLCipher with
`SQLCIPHER_OMIT_DEFAULT_LOGGING`, so that its log does not go to stderr
over the terminal client; build from the repository to keep this flag.

## storage and security scope

client and server profiles use a password-wrapped random database key.
SQLCipher stores application and MLS state in the same database and
transaction. no Apple key-storage service is required. `key.bin` contains
the encrypted key wrapper; `vault.db` and its journal hold encrypted data.
a copy of the profile directory is not a backup: two running copies disturb
each other in each chat. use the [backup](docs/usage.md#backup-and-restore)
of the client.

the vault is the only store for user names, chat names, messages, drafts,
read markers, and server addresses. two names stay visible on disk. the
profile directory name is visible, because the program must find a profile
before it can unlock it, so do not use a personal name with `-p`. a log
file is readable, so it exists only after `--log-file` and contains no user
data.

the requirement is that application secrets and message content do not
reach disk in plaintext. the foundation tests scan real profile files and
exercise process crashes. they do not prove protection against all OS
dumps, terminal recordings, hibernation, or hostile profile rollback.

each chat has its own identity and its own log on the server, so members of
one chat cannot recognize a person in another chat. the server can see that
one network address reads several logs. profiles and codes of the earlier
format do not open. the server database of protocol version 3 is not kept
and not migrated.

the current resource limits include 128 chats and 1000 waiting outgoing
records. a contact code lives 24 hours. the server keeps records for 14
days and at most 64 MiB for each log.

the service can observe log traffic and standard MLS header metadata.
peer-code comparison checks identity binding; it is not a guarantee that no
interception or endpoint compromise has occurred. see the threat model and
evidence reports for the exact scope.

## license

original project work is available under the [MIT license](LICENSE). keep
its copyright and permission notice when distributing copies or substantial
portions. dependencies and third-party assets retain their own licenses;
see [distribution licensing](docs/licensing.md).

## contribution rules

use English with simple technical wording. keep source and Markdown lines
at most 75 characters long. comment blocks normally have at most three
lines; rare comments directly before a function may have up to ten. update
this README when a significant change affects it. follow the repository
instructions for checks and commit messages.

to find the code of a task, start with the [feature map](docs/features.md)
(each feature, its code, and its tests) and the
[code map](docs/code-map.md) (each module in one line).
[AGENTS.md](AGENTS.md) holds the rules for AI agents and for each
contributor: tests, documentation, navigation, and git.

## links and references

- [about tnom](ABOUT.md)
- [usage: the reference](docs/usage.md)
- [release 0.1](docs/release.md)
- [testing](TESTING.md)
- [feature map](docs/features.md)
- [code map](docs/code-map.md)
- [plans and designs](docs/superpowers/README.md)
- [backlog](docs/backlog.md)
- [open defects](https://github.com/crazybrake/tnom/issues)
- [group admission plan][admission]
- [project overview](PROJECT.md)
- [repository instructions](AGENTS.md)
- [coding style](docs/rules/code.md)
- [Markdown rules](docs/rules/markdown.md)
- [approved first-chat design][design]
- [console interface design][console]
- [terminal library decision](docs/adr/0003-terminal-library.md)
- [identity and log for each chat][adr4]
- [groups design][groups]
- [console interface evidence](docs/evidence/04-console-ui.md)
- [implementation plan][plan]
- [protocol](docs/protocol.md)
- [table of the codes](docs/protocol.md#codes)
- [storage](docs/storage.md)
- [threat model](docs/threat-model.md)
- [standards](docs/standards.md)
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
- [ratatui]
- [crossterm]
- [Rust installation guide]
- [Cargo build documentation]

[admission]: docs/superpowers/plans/2026-11-08-group-admission.md
[design]: docs/superpowers/specs/2026-10-30-first-chat-design.md
[gateways]: docs/superpowers/specs/2026-11-13-gateways-design.md
[gw-access]: docs/superpowers/specs/2026-11-13-gateways-access-design.md
[plan]: docs/superpowers/plans/2026-10-30-first-chat.md
[console]: docs/superpowers/specs/2026-10-31-console-ui-design.md
[groups]: docs/superpowers/specs/2026-11-03-groups-design.md
[adr4]: docs/adr/0004-identity-and-log-for-each-chat.md
[OpenMLS]: https://openmls.tech/
[SQLCipher]: https://www.zetetic.net/sqlcipher/
[rusqlite]: https://github.com/rusqlite/rusqlite
[rustls]: https://rustls.dev/
[ratatui]: https://ratatui.rs/
[crossterm]: https://github.com/crossterm-rs/crossterm
[Rust installation guide]: https://rust-lang.org/tools/install/
[Cargo build documentation]:
  https://doc.rust-lang.org/cargo/commands/cargo-build.html
