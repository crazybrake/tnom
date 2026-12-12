# console user interface design

## status and scope

the owner approved this design in conversation on 2026-10-31. the written
spec needs owner review before the implementation plan starts.

this cycle replaces the terminal client, adds a user-interface-neutral
application layer, and gives the client and the server conventional Unix
command-line options and safe debug modes.

this cycle does not change the protocol, MLS use, or queue service logic.
it excludes:

- replies, edits, deletion, and reactions, which need protocol changes.
- image transfer, which needs protocol and size-limit changes.
- the graphical client.
- an external editor. the owner rejected this feature because the editor
  can keep message plaintext in swap, backup, and undo files.
- configuration files and translated user interface text.

## goals

- a person can use the chat without a printed key table.
- the look and flow are comparable to Claude Code and Codex, and better
  than classic IRC clients.
- a later graphical client gets the same functions from the same layer.
- a later image paste feature does not need a redesign of the composer or
  the message view.
- `im` starts with no arguments.
- macOS and Linux pass all tests and real terminal checks.

## architecture

```text
im-tui (ratatui)      later GUI
      | Action           | Action
      v ^ State          v ^ State
      im-app, with no terminal types
      | worker commands and events
      v
   im-core, im-net, im-wire
```

### `im-app`, a new crate

- `Action` lists all user operations. a slash command and a later GUI
  button make the same `Action`.
- the command registry is the only definition of command names, arguments,
  descriptions, and availability. parsing, completion, and `/help` use it.
- `State` holds chats, the active chat, unread counts, the composer draft,
  search results, and notices. only an `Action` or a worker event changes
  it. it can be tested without a terminal.
- the profile worker thread moves here from `im-tui`. network and storage
  work continue to stay out of the input and draw thread.
- search runs on decrypted history in process memory. it writes no index,
  so it adds no data at rest.
- default profile paths come from `im_core::paths`, because `imd` needs the
  same rules and must not depend on `im-app`. a later GUI uses this module
  and gets the same profile.

### `im-cli`, a new crate

this crate holds what only executables need: common options, log setup,
exit codes, and password input from a descriptor. `im-app` does not depend
on it, so that a later GUI gets no command-line code.

### `im-tui`

this crate only maps terminal events to `Action` values and draws `State`.
it contains no application logic. the current `ui.rs` is removed. the new
code has separate modules for layout, message view, composer, overlays, and
key mapping.

### `im-core`

the additions are small:

- `MessageView` exposes the stored timestamp.
- a chat can get a new local label.
- each chat stores a read marker, so that unread counts survive a restart.

existing profiles continue to open. missing new fields get safe defaults:
the local label stays as it is, and existing messages count as read.

### later image support

this cycle adds no placeholder types for images. it keeps two properties:

- all pasted content enters the composer through one function that gets the
  complete paste event.
- the message view computes height per message, not per text line, so that
  a later image block can fit in the view.

## screen

the client uses the alternate screen and one column. it has no permanent
chat panel. message text does not stay in terminal scrollback after exit.

```text
 bob ✓ verified                         carol 2 ●
 ─────────────────────────────────────────────────
 14:02 bob   hello
 14:03 you   how are you?                       ✓✓
 ───────────────────── new ───────────────────────
 14:03 bob   fine, and you?

 ╭───────────────────────────────────────────────╮
 │ › /re                                         │
 ╰───────────────────────────────────────────────╯
   /rename NAME    set the local name of this chat
 ● online · alice · ^K chats · / commands
```

- the top line shows the chat name and verification state. it also shows
  one other chat with unread messages, or the total if there are several.
- each message line shows time, sender, and text. outgoing messages show
  `·` for queued, `✓` for accepted by the server, and `✓✓` for received by
  the peer. a delivery problem appears directly below its message.
- a `new` line marks the first unread message. a chat becomes read when it
  is open and its view is at the bottom.
- the composer grows up to one third of the screen height. it shows a byte
  count near the 32768-byte limit and refuses to send above the limit.
- the bottom line shows connection state, a short identity value from the
  vault, the scroll position, and key hints.

### other states

- first start and unlock: a centered form with masked secret fields.
  secrets never enter the message composer.
- no chats: a short text that names `/invite` and `/join`.
- changed peer key: a red line below the top line. send is blocked, and the
  draft stays.
- `/invite`: an overlay shows the code. `y` copies the code with a system
  clipboard program. over SSH, or with no such program, it uses OSC 52.
  only this explicit key copies the code.
- the client does not capture the mouse, so terminal selection works.
- below 40 columns or 10 rows, the client asks for a larger window. state
  stays unchanged.

### text and color

- user interface text is English.
- colors use the terminal palette. `NO_COLOR` and `--color` are respected.
- control characters in incoming text are removed before display.

## commands

| command | action |
| --- | --- |
| `/help [CMD]` | show all commands or one command |
| `/chats` | open the chat list |
| `/open NAME` | open a chat |
| `/invite` | create an invitation |
| `/join CODE` | accept an invitation |
| `/verify` | compare and confirm the identity code |
| `/rename NAME` | set the local chat name |
| `/search TEXT` | search in the current chat |
| `/status` | show connection, server, profile, and version |
| `/debug` | show the debug overlay, only with `--debug` |
| `/quit` | quit |

- `/` at the start of an empty composer opens suggestions. Tab completes.
- an unknown command is not sent as a message. the client shows an error
  and keeps the text, so that a typing error does not reach the peer.
- `//text` sends text that starts with `/`.
- a command must start the composer. a command after a draft is message
  text.
- `/join` accepts a code with line breaks and box characters. multi-line
  `/join` text is not a message and is not stored as a draft, because the
  code is a secret. a text that starts with `im1:` is refused with a hint.
- while a search is open, Enter, Down, and Up move between matches, so that
  Enter cannot send a draft. a command still runs. Esc closes the search.

## keys

| key | action |
| --- | --- |
| Enter | send |
| Shift-Enter, Alt-Enter, Ctrl-J | new line |
| Up, Down | move the cursor in a multi-line composer |
| Page Up, Page Down | scroll the message view |
| Ctrl-K | select a chat, with a name filter |
| Ctrl-F | search; Enter or Down: next match; Up: previous match |
| Ctrl-A, Ctrl-E, Ctrl-W, Ctrl-U | edit as in readline |
| Esc | close the overlay or search |
| Ctrl-C | clear the composer; quit if it is empty |
| Ctrl-Q | quit and keep the draft |

many terminals cannot send Shift-Enter as a separate key. the client asks
for the kitty keyboard protocol when it is available. Ctrl-J always works.

paste uses bracketed paste. pasted line breaks stay in the composer and do
not send the message.

## command line

the executables are `im` and `imd`. the crate names do not change.

| option | program | meaning |
| --- | --- | --- |
| `-h`, `--help` | both | show help with the resolved default profile |
| `-V`, `--version` | both | show version and commit |
| `-p`, `--profile NAME-OR-PATH` | both | select a profile |
| `-v` up to `-vvv`, `-q` | both | info, debug, trace; errors only |
| `--log-file PATH` | both | write the log to a file |
| `--log-format text\|json` | both | select the log format |
| `--color auto\|always\|never` | both | select color use |
| `--password-fd N` | both | read the password from a descriptor |
| `--completions SHELL` | both | print shell completion |
| `--man` | both | print the manual page |
| `-l`, `--listen HOST:PORT` | `imd` | select the listen address |
| `--setup` | `imd` | create or rotate the enrollment secret |
| `--check` | `imd` | validate the setup and exit |
| `--print-pin` | `imd` | print the TLS pin and exit |
| `--debug` | `im` | enable the `/debug` overlay |
| `--check-terminal` | `im` | report terminal capabilities and exit |

passwords are not accepted as arguments.

### default profile

`im` with no arguments must work.

- `im` uses `$XDG_DATA_HOME/im/default`. if `XDG_DATA_HOME` is not set or
  is not absolute, it uses `~/.local/share/im/default`. macOS and Linux use
  the same rule, so that the documentation has one path.
- `-p` or `IM_PROFILE` selects another profile. a value with no `/` is a
  name in the same directory, so `im -p work` is `~/.local/share/im/work`.
  a value with `/` is a path.
- the client creates missing parent directories with mode 0700. the first
  start with a missing profile opens the setup form.
- if the home directory is unknown and no path is given, the client exits
  with code 78 and names the missing value.
- `/status` and `--help` show the profile in use.

`imd` uses the same name and path rules, with its own values:

- `-p` or `IMD_PROFILE` selects the profile. the name is separate from
  `IM_PROFILE`, so that one shell can run both programs.
- if neither is set, it uses `$STATE_DIRECTORY/profile` when systemd sets
  `STATE_DIRECTORY`. otherwise it uses `$XDG_DATA_HOME/imd/default` or
  `~/.local/share/imd/default`.
- the default listen address is `127.0.0.1:7443`. `-l` or `IMD_LISTEN`
  changes it. a non-local address is never a default.

### process behavior

- `imd` stays in the foreground and writes logs to stderr. systemd or
  launchd manages it as a service.
- SIGTERM stops `imd` in an orderly way. SIGHUP opens the log file again.
  SIGUSR1 writes counters to the log.
- exit codes follow `sysexits`: 64 for usage, 69 for an unavailable
  service, 77 for no permission, 78 for configuration, and 70 for an
  internal failure.
- `im -v` with no `--log-file` is a usage error when stderr is a terminal,
  because log lines would damage the screen.
- `--password-fd` reads to a line break or end of file and clears the
  buffer after use. the setup form still asks for other values.

## data at rest

all user data is encrypted on disk.

- the encrypted `vault.db` is the only store for user names, chat names,
  messages, drafts, read markers, and server addresses. this includes
  SQLite WAL and journal content, which SQLCipher encrypts.
- `key.bin` contains only the wrapped database key and its parameters.
- the client writes no cache, history, state, or scratch file outside the
  vault. new fields in this cycle use the vault.
- the identity value on the bottom line comes from the vault, not from the
  directory name of the profile. the vault has no user name yet.

the program must find a profile before it can unlock it, so one name stays
visible: the profile directory name. the default is `default`, which shows
no personal data. help and the README tell the user not to use a personal
name with `-p`. a value from `-p` also stays in shell history.

## product name

`im` is a working name. a later rename must not need a code search.

- one `brand` module in `im-core` is the only definition of the product
  name, the server name, the display name, and the environment variable
  prefixes.
- help, version text, manual pages, completion, user interface text,
  default paths, and environment variable names use this module.
- Cargo must have the executable names in `[[bin]]`. a test checks that
  these names are equal to the `brand` values.
- format identifiers are not part of the brand: `im1:`, `IMKEY001`,
  `IMINV001`, `im-peer-verification-v1`, and similar values. a change to
  them breaks existing profiles, invitations, or identity codes. a rename
  keeps them.
- crate and module names such as `im-core` and `im_*` are internal, and a
  rename can keep them.

## logs and debug

logs must not expose secrets or user data at any level. a log file is the
only file that is not encrypted, because a person must be able to read it
when a profile does not open. the file exists only after an explicit
`--log-file`, and it has mode 0600.

- logs contain operation types, sizes, durations, error codes, and short
  hashes of identifiers. the hash uses a random value for each process, so
  that two runs cannot be linked and known names cannot be tested.
- logs never contain message text, typed characters, user names, chat
  names, server addresses of a client, passwords, invitation codes, tokens,
  or keys.
- key events are logged by kind only.
- dependency logs from `openmls`, `rustls`, and similar crates are not
  connected, because their trace output can contain key material. `IM_LOG`
  and `IMD_LOG` select only `im_*` modules.
- `/debug` shows connection state, send queue size, sync durations, and
  recent error codes.
- `harden_process` stays active. debug modes do not enable core dumps.
- a panic restores the terminal and prints only the source location.

## testing

- `im-app`: command parsing, unknown commands, `//`, availability, state
  changes, unread counts, search, and profile path rules. one test checks
  that each registry entry makes an `Action` and appears in `/help`.
- `im-tui`: screen snapshots with the ratatui `TestBackend` at widths 40,
  80, and 120, with Cyrillic, CJK, and emoji text. tests keep the current
  properties: confirmation uses the displayed code, a changed key blocks
  send and keeps the draft, and new messages do not move a scrolled view.
- real terminal: `scripts/prove_first_chat.py` is rewritten for the new
  interface. it keeps all current scenarios: complete 32768-byte raw and
  paced messages, verification, restart, and recovery. it adds paste,
  multi-line input, Ctrl-K, search, window resize, and a start with no
  profile argument. it runs on macOS and in the Linux container.
- command line: exit codes, help, refusal of password arguments,
  `--password-fd`, default profile paths, and `imd` signals.
- secrets in logs: a full scenario runs with `-vvv` and known values. the
  test fails if the log contains a known message, draft, chat name, peer
  name, server address, password, invitation, or token.
- data at rest: the same scenario scans the raw bytes of all files in the
  data directories, while the client runs and after it exits. the test
  fails if a file contains one of these values. the only allowed plain name
  is the profile directory name.
- product name: a test checks the `[[bin]]` names and the help output
  against the `brand` values.

## migration steps

each step leaves the project in a working state with passing tests.

1. `im-core`: the `brand` module, timestamps, chat rename, and read
   markers, all stored in the vault.
2. `im-app`: move the worker and the logic. the old interface temporarily
   uses this layer, so that current checks prove the move.
3. new `im-tui`: replace the interface and remove ncurses.
4. command line and logs: `im`, `imd`, `clap`, `tracing`, signals, and
   `/debug`.
5. proof and documents: run both platforms, record evidence, and update the
   README. add ADR 0003 for the change from ncurses to ratatui and
   crossterm, and update `PROJECT.md` items 9 and 10 and the threat model.

## dependencies

- `ratatui` and `crossterm` replace `ncurses`. the native ncurses build
  requirement goes away.
- `clap`, `clap_complete`, and `clap_mangen` parse options and generate
  completion and manual pages.
- `tracing` and `tracing-subscriber` write logs. no bridge from the `log`
  crate is installed.
- `signal-hook` handles signals in `im` and `imd`.

## links and references

- [project overview](../../../PROJECT.md)
- [first chat design](2026-10-30-first-chat-design.md)
- [threat model](../../threat-model.md)
- [coding style](../../rules/code.md)
- [Markdown rules](../../rules/markdown.md)
- [ratatui](https://ratatui.rs/)
- [crossterm](https://github.com/crossterm-rs/crossterm)
- [XDG base directory specification][xdg]

[xdg]: https://specifications.freedesktop.org/basedir-spec/latest/
