# Gateways stage E: design

## status

the owner agreed on the scope and the approaches on 2026-11-21. part 0 of
stage E (defect fixes, the voucher in an open profile) is merged. this file
is the design of the main part.

## intent

stage E closes the access work before release 0.1
([release](../../release.md)): the owner and a few friends on the owner's
server, the terminal client and the macOS client. the owner found on live
devices that a person who gets access does not learn it, that a new member
reads "no invitations left" when the server only waits, that a one-time
group code asks for a note that nobody reads, and that a chat on a new
device looks empty, as if data were lost. the operator also needs to run
`imd` as a service, with no terminal.

success: each case above gives the person a true line on the screen, and
`imd` starts under systemd, launchd, or Docker with no shell wrapper.

## scope

1. part A, the moved chat: a grey line at the start of a chat that came to
   a new device.
1. part B, the access line: "You have access to SERVER now" after a grant.
1. part C, the delay of a new member: the server tells the end of the
   delay, and the clients say "You can invite from DATE".
1. part D, no note for a one-time group code.
1. part E, `imd` under a supervisor: the password from a file, systemd
   credentials, or the environment.

## non-goals

- the end of enrollment. the owner decided on 2026-11-21: enrollment and
  `ims1:` stay in the core and the server. their removal from the GUI and
  the terminal first start waits for a later stage.
- `imd --setup` with no terminal: setup stays an interactive, one-time step
  of the operator (approach E-a below).
- the history of a moved chat (devices stage 3c).
- a reply with a quote, the choice of the server of a new chat, the new
  code prefix: other items of the backlog.

## anti-goals

- an old client of 0.1.x stops working with the new server. each protocol
  change in this stage is a new operation behind a named feature; no
  existing frame changes ([release](../../release.md), "versions").
- a secret in the environment of a process, in `systemctl show`, or in a
  log line.
- a line that says something false: an access line before the access works,
  a delay date for a person who is not in a delay.

## approaches

### the end of the delay (part C)

the reply `Balance { invite, next_at }` gives the end of the delay in
`next_at`, but the same reply comes when the budget is spent. `Reply` has
`deny_unknown_fields`, so a new field in `Balance` breaks each old client.

- C-a, picked: a new operation `InviteState { secret }` behind a new
  feature `invite_state`. its reply
  `InviteState { invite, next_at, delayed }` adds `delayed: bool`. a new
  client sends it when the gateway names the feature, else `Balance` as
  today. exact, and it follows the `--invite-delay-days` of the server.
- C-b, not picked: the client keeps the time of its redeem of a right and
  adds 7 days. no protocol change, but wrong when the operator changes the
  delay, on a second device, and in an old profile.

### `--setup` of `imd` (part E)

- E-a, picked: `--setup` stays as it is and needs a terminal: it writes the
  enrollment secret and the server code to `/dev/tty`. only the start of
  the service reads the password from the new sources.
- E-b, not picked: `--setup` with no terminal writes the secrets to a file
  with mode `0600`. it gives a full unattended install, but one more file
  with a secret on the disk.

### parts A, B, D

one sensible way each; the owner agreed on them as written below.

## part A: the moved chat

today a chat that comes to a new device by the transfer of devices stage 3a
is empty: MLS gives a new leaf no key of an older epoch, and the server
keeps only ciphertext for 14 days.

- when a transferred chat (direct or group) is added on the new device (the
  adopt path of
  [`transfer.rs`](../../../crates/im-core/src/client/transfer.rs) and
  [`adopt.rs`](../../../crates/im-core/src/client/adopt.rs)), the device
  puts one local system line at the start of the chat: "Earlier messages
  are on your other devices".
- no protocol change; the line is not sent. it is an event line, so it is
  not unread and cannot be deleted, as the other event lines.
- a chat that the device made or joined itself after the link gets no line.
- devices stage 3c later replaces the line with the moved history.

tests: a transferred direct chat and a transferred group show the line once
as the first row (in `crates/im-evidence/tests/devices_sync.rs`); a chat
made on the new device after the link does not.

## part B: the access line

today the asking device redeems a grant in sync (`asks.rs`, the loop over
`ask.grant`), and nothing tells the person.

- after a good `redeem_right` of a grant, the core adds a local event line
  to the chat of the ask: "You have access to SERVER now". SERVER is the
  shown name of the gateway.
- with part C: when the new registration is in its delay, the line goes on:
  "You can invite from DATE." the date comes from `invite_state` of that
  gateway, read right after the redeem. with no feature, or when that read
  fails (a network error), the line has no second sentence and is still
  true; the date shows in Status and in the "+" menu at the next read
  (builder call, 2026-11-21).
- the ask control is not offered for a gateway where the profile has a
  registration (the GUI bar and the member menu, and `/access ask` answers
  with the existing `HasAccess` text before any request).
- the line shows on the device that redeemed the grant; the other own
  devices get the registration by their own path and no line.

tests: `crates/im-evidence/tests/access.rs`, an ask, a grant, a sync of the
asker: one event line with the text, on that device only; a redeem that
fails gives no line.

## part C: the delay of a new member

### protocol

- feature name `invite_state` in `hello` (`im-wire`, `features`).
- request `Operation::InviteState { secret: Token }`.
- reply `Reply::InviteState { invite: u32, next_at: u64, delayed: bool }`:
  `invite` and `next_at` as `Balance`; `delayed` is true while
  `now < delay_until` of the registration.
- server storage (builder call, 2026-11-21): the existing fields cannot
  tell the delay from a spent budget, because `invite_refill_at` is in the
  future in both cases. the registrations table gets a column `delay_until`
  (seconds, 0 for none). a registration from a right writes
  `now + invite_delay`; a voucher registration writes 0. the schema
  migration adds the column with 0 for each existing row, so each old
  registration reads "not delayed", and the data of the server stays.
- errors as `Balance`: `unauthorized` for an unknown secret.
- `Balance` stays as it is, for old clients.
- the protocol document gets the operation, the reply, the feature, and an
  example frame.

### client

- the core reads `InviteState` when the gateway names the feature, else
  `Balance` with `delayed: false`. `GatewayView.invite_balance` keeps
  `(invite, next_at)`; a new field `GatewayView.invite_delayed: bool`
  carries the flag.
- texts:
  - `balance_text` in delay: "0 left, you can invite from DATE"; else as
    today ("N left", "0 left, next on DATE").
  - the reason of the off "Invitation with access" item and of the accept
    of an ask in delay: "A new member can invite from DATE"; else the
    existing "You have no invitations left on this server now; the next one
    comes on DATE".
  - the general sentence of part 0 ("A new member gets the first one some
    days after the join.") goes away.

tests: `im-server` unit tests of `invite_state` (a voucher registration is
not delayed; a registration from a right is delayed until its
`invite_refill_at`; after that it is not); `im-evidence/tests/access.rs`, a
right registration reads `delayed: true` and a voucher one `false`; a
gateway without the feature gives `false` with no request of the new kind;
`im-app` text tests; `im-gui` reason tests.

## part D: no note for a one-time group code

the owner decided on 2026-11-21 (the BUGS.md entry "the note of a joiner by
a one-time code is lost"):

- `CodePreview::Group` tells if the code admits at once
  (`InviteKind::Once`): a new field `at_once: bool`.
- GUI "Enter a code" shows the note field only for a group code that is not
  at once.
- terminal: `/join CODE NOTE` with an at-once code is refused with "This
  code admits you at once; nobody reads a note" and posts nothing;
  `/join CODE` works.
- core: `join_with_note` refuses a note for an at-once code.
- the stage D design and the protocol document say that the note is for a
  link code only.

tests: `im-core` preview of a once code and a link code; `im-app` state
test of the refused `/join CODE NOTE`; `im-gui` join sheet with a once code
has no note field; `im-evidence/tests/groups.rs`, `join_with_note` with a
once code fails and posts nothing.

## part E: `imd` under a supervisor

the order of the password sources at a start of the service (not
`--setup`):

1. `--password-fd N`: as today.
1. `--password-file PATH`, and the environment variable `IMD_PASSWORD_FILE`
   (the `*_FILE` form of Docker secrets). the path is in the environment,
   not the secret. the file must be a regular file with no write right for
   the group and the others, else `imd` refuses to start with a clear
   error. a file that the others can read gives a warning in the log. the
   owner can be any user, because Docker mounts its secrets as root with
   mode `0444` (builder call, 2026-11-21). one trailing newline is removed.
1. `$CREDENTIALS_DIRECTORY/imd-password`: systemd `LoadCredential` or
   `LoadCredentialEncrypted`, read with no option.
1. the terminal prompt, as today, when no other source is set.

- with no terminal and no source, `imd` exits with an error that names the
  sources.
- two sources set at once: the first in the order above wins, and the log
  names which source was used (not the value).
- the password is held in `Zeroizing`.
- `--setup` is unchanged (approach E-a).
- no password in an environment variable (the owner decided on 2026-11-21):
  a value there shows in `/proc/PID/environ`, `systemctl show`, and
  `docker inspect` even after the process removes it.

documents: README.md (each option and variable, its default, an example), a
systemd unit with `LoadCredential`, a launchd plist with a password file,
and a Docker example with a secret file, in a new `docs/server-service.md`;
the [threat model](../../threat-model.md) gets the password sources and
their risks.

tests (`crates/im-server/tests/server_process.rs`): a start with no
terminal from each source; a file with mode `0622` (writable by others) is
refused; a file with mode `0644` starts with a warning in the log; no
terminal and no source gives the named error.

## order of the work

parts A, B, D, C, E are independent, except that B uses C for its second
sentence. the plan does A, D, C, B, E: small and local first, the protocol
change before the line that uses it, the server service last.

## left to the builder

- the exact place of the line insert in the adopt path, as long as it runs
  once for each transferred chat.
- the names of new helper functions and test helpers.
- the layout of `docs/server-service.md`.

## links and references

- [plans and designs](../README.md)
- [release 0.1](../../release.md)
- [backlog](../../backlog.md), "start of the server under a supervisor", "a
  moved chat says where its older messages are", "access and note
  follow-ups (2026-11-21)"
- [defects](../../../BUGS.md)
- [protocol](../../protocol.md)
