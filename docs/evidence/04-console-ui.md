# console interface evidence

## scope

this report covers the slash-command terminal client, the `im-app` layer,
and the options, signals, and logs of `im` and `imd`. it uses the
[design][design] and the [plan][plan]. the review section records the
result of the final branch review.

## results

both platforms ran the same commit, `ac7d68d`.

| check | macOS (Apple Silicon) | Linux (container, aarch64) |
| --- | --- | --- |
| `cargo test --workspace` | 291 passed | 291 passed |
| `prove_first_chat.py --probe-burst` | 117 checks passed | 117 checks |
| final proof line | `PASS first_chat_complete` | the same |

the proof uses real `im` and `imd` processes in PTYs. it keeps the earlier
scenarios: complete 32768-byte raw and paced messages, verification,
restart, recovery, and a bounded quit with a stalled service. new named
checks include `default_profile_start`, `paste_multi_line`,
`slash_paste_not_run`, `unknown_command_not_sent`,
`wrapped_join_is_not_sent`, `parallel_join_is_announced`, `chat_picker`,
`search_moves_between_hits`, `window_resize`, `rename_survives_restart`,
`unread_survives_restart`, `sigterm_keeps_draft`,
`no_scrollback_after_exit`, `slash_text_is_not_stored`,
`log_has_no_user_data`, and `disk_has_no_user_data`.

## defects found by real use

each of these passed the unit tests before a real terminal or the owner
found it. each now has a test.

- OSC 52 copy had no effect in the terminal of the owner, and the program
  cannot detect this. `y` now uses a system clipboard program first.
- `/join` with a code that had line breaks became a message to the peer.
- the event loop wrote to the terminal 25 times per second with no change.
- identity codes wrapped inside a group of digits.
- on Linux, the tail of a large paste waited for the next key, because of
  the default crossterm input source.
- a failed `/join` named no reason.
- a person who joined by another invitation was not visible.
- a chat that waited for a used invitation gave no explanation.

## limits

- the proof does not run a real clipboard program or a real terminal
  emulator. it uses `pyte` as a terminal model. the owner tested copy by
  hand on macOS.
- Shift-Enter needs a terminal with the kitty keyboard protocol. PTY checks
  use Ctrl-J, and key mapping tests cover Shift-Enter and Alt-Enter.
- the mark for a new chat does not survive a restart. unread message
  counts do.
- a command must start the composer, so a person must clear a draft or
  send it before a command.
- this PoC is not ready for production use.

## links and references

- [console interface design][design]
- [implementation plan][plan]
- [terminal library decision](../adr/0003-terminal-library.md)

[design]: ../superpowers/specs/2026-10-31-console-ui-design.md
[plan]: ../superpowers/plans/2026-10-31-console-ui.md
