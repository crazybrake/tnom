# rename to tnom

## status

design for release 0.1. a small change: one branch, `feat/rename-tnom`.

## intent

the product gets its name: `tnom`, the full name "Trust No One Messenger".
the code prefix `im:` changes to `tnom:`. iOS holds `im:` for iMessage, so
the iPhone camera opens our QR codes in Messages
([BUGS.md](../../../BUGS.md), "the iPhone camera opens an invitation QR
code in Messages"). the rename is in the scope of
[release 0.1](../../release.md).

## goals

- each name that a person sees, types, or configures is `tnom`: the
  executables, the environment variables, the profile directories, the
  texts, and the documents.
- each new code starts with `tnom:`.

## non-goals

- no migration. a profile, a server database, a Keychain item, and an
  environment variable of the old names are not read. 0.1 is not released,
  so no data must stay.
- an `im:` code is not read. it is text that is no code, with no special
  message.
- the crate names (`im-core`, `im-wire`, and the others) and the format
  identifiers (key domains such as `im-code-envelope-v1`, magics such as
  `IMINV010`, the old forms `imv1:` and `ims1:`) do not change: they are
  internal, and a change breaks formats for no gain.
- the iOS client is out: it registers the URL scheme `tnom:` on its own
  branch.

## approaches

1. one change for all names and the prefix (chosen): the prefix changes
   with the name, and one pass over the code and the documents gives fewer
   conflicts.
2. the prefix first, the names later: two passes over the same documents,
   and the prefix for a time does not match the name. not chosen.

## the names

| now | new |
| --- | --- |
| `im` (terminal client) | `tnom` |
| `im-gui` (macOS client) | `tnom-gui` |
| `imd` (server) | `tnomd` |
| `IM_PROFILE`, `IM_LOG`, `IM_DEBUG_*` | `TNOM_PROFILE`, `TNOM_LOG`, `TNOM_DEBUG_*` |
| `IMD_PROFILE`, `IMD_LOG`, `IMD_LISTEN`, `IMD_PUBLIC_ENDPOINT`, `IMD_PASSWORD_FILE` | `TNOMD_*` |
| `~/.local/share/im/`, `~/.local/share/imd/` | `~/.local/share/tnom/`, `~/.local/share/tnomd/` |
| systemd credential `imd-password` | `tnomd-password` |
| Keychain service `im` | `tnom` |
| code prefix `im:` | `tnom:` |

- [brand.rs](../../../crates/im-core/src/brand.rs) holds each product name
  and environment name; a new constant holds the full name "Trust No One
  Messenger" for the About window, `--help`, and README.md.
- the GUI process name in the menu bar comes from `DISPLAY_NAME` (now
  "im-gui"; [backlog](../../backlog.md), "product name").
- `PREFIX` in [envelope.rs](../../../crates/im-wire/src/envelope.rs) is
  `tnom:`. the code search of the composer (`code_warning`, `find_code` in
  [commands.rs](../../../crates/im-app/src/commands.rs)) looks for words
  that start with `tnom:`.
- a name that does not come from `brand.rs` now (the Keychain service in
  `platform/macos.rs`, the credential name in `im-server/src/main.rs`, the
  environment name `IMD_PASSWORD_FILE`) moves into `brand.rs`.

## documents

README.md, each document under `docs/` that names a program, a variable, a
path, or a code ([imd as a service](../../server-service.md) included),
[release 0.1](../../release.md) (the rename is in the scope),
[features](../../features.md), and [code map](../../code-map.md). the
BUGS.md entry of the QR code and the backlog item "product name" go in the
commit that fixes them. the plans and specs of earlier stages keep the old
names: they are history.

## tests

the tests that name a program, a variable, a path, or a prefix change with
the code. a test shows that a new code starts with `tnom:` and that an
`im:` text is no code. the full workspace runs one time before the merge.

## left to the builder

the order of the tasks, the exact text of `--help` and of the About window,
and the search for each old name in the code and the documents.
