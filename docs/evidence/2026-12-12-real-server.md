# real-server check of 2026-12-12

## scope

source commit: `857a415`, branch `fix/group-first-send`, on macOS.
the owner supplied one voucher for this check. two new, isolated,
encrypted profiles used the owner's onion server through embedded Tor.
the owner's existing profiles and the server configuration were not changed.

this is automatic evidence against a real remote service. it does not
replace an owner acceptance check or change a scenario's live mark.

## results

| check | method | result |
| --- | --- | --- |
| first start from a voucher | actual `tnom` in a projected PTY | passed; password and voucher not echoed |
| reopen and send in both directions | actual `tnom` and an app peer | passed; text painted in the terminal; exact bytes checked at the peer; reply painted |
| first-start backup warning | actual `tnom` password form | passed; warning visible before any password was entered |
| direct text with Cyrillic, Hebrew, and emoji | two app sessions | passed; exact UTF-8 bytes at the recipient |
| direct unread and message deletion | two app sessions | passed; unread retained while unselected, then removed on deletion |
| create a group and join by a one-time code | two app sessions | passed |
| first text after the one-time join | two app sessions | passed; recipient bytes and sender acknowledgement checked |
| delete an unread group text | two app sessions | passed; unread count returned to zero |
| leave, request through a reusable link, approve, send | two app sessions | passed; leave reached the owner; first text after approval reached the owner |
| remove a member, then leave locally | two app sessions | passed; the removed member saw Expired and removed the group |

the corrected GUI run also passed, using the real `Root`, `Shell`, views,
Metal renderer, keyboard events, and a separate app peer on the remote
server. the harness used a headless window and the fake platform adapter;
it did not drive a normal macOS window or native password controls.

- a message typed into the composer and sent with Enter reached the peer
  with exact bytes; a fresh reply reached the GUI.
- an unread direct-chat count stayed present in the list after 1.5 seconds.
  this did not reproduce or close the owner's intermittent unread defect.
- after an actual row click reopened the chat, a keyboard draft was made.
  the peer left. the GUI showed Read only and Draft (copy only), retained
  the draft, and ignored further typing and Enter. the screenshot was
  inspected; the earlier Setup pending notice was absent.

## limits and observations

the first contact-code attempt exceeded the harness deadline of 180 seconds
after a successful profile reopen. a retry with the same profile succeeded.
the cause is not established; no server restart or second voucher was used.
see [the backlog](../backlog.md#real-server-contact-code-wait).

the early deletion harness needed a clean read baseline and had to wait
for a stored message with an available delete control. early GUI harness
runs needed corrected coordinates, clearing a retained synthetic draft,
and an actual row click when returning from the list. those incomplete
runs are not passing product checks.

no full workspace rerun, coverage, Clippy, server restart, Snowflake,
Touch ID, or physical iPhone UI check ran in this task. the full workspace
batch evidence remains in [release 0.1](../release.md).

private harnesses, encrypted profiles, and screenshots stay outside git.
no voucher, server address, signing identity, or personal device identifier
is included in this report.

## links and references

- [release 0.1](../release.md)
- [open owner defects](../../BUGS.md)
- [GUI stand](../../tools/gui-stand/README.md)
