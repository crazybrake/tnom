# terminal library

## status

accepted by the project owner on 2026-10-31. this decision replaces the
ncurses choice in the first-chat design for the terminal client.

## context

the first terminal client used ncurses. the owner rejected its interface
and asked for a slash-command client on the level of Claude Code and
Codex. the new client needs Shift-Enter, bracketed paste, multi-line input,
and later terminal images. a later graphical client must keep the same
functions.

ncurses does not parse these key modes or paste events, and its screen
buffer conflicts with terminal image protocols. hand-written ANSI output
would need new code for key parsing and Unicode width.

## decision

use `ratatui` and `crossterm` for the terminal client. put all application
rules in the `im-app` crate, which has no terminal types.

## consequences

- the native ncurses build requirement goes away.
- screen tests can run with no PTY, on real ratatui buffers.
- the project has more Rust dependencies, which must stay pinned in
  `Cargo.lock`.
- terminal behavior now depends on crossterm. real PTY checks stay in the
  proof on macOS and Linux for this reason.

## links and references

- [console interface design][design]
- [first-chat design][first]
- [project overview](../../PROJECT.md)

[design]: ../superpowers/specs/2026-10-31-console-ui-design.md
[first]: ../superpowers/specs/2026-10-30-first-chat-design.md
