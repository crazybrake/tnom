# common rules

1. project language: English (Simplified Technical English)
1. markdown docs see docs/rules/markdown.md
1. coding style see docs/rules/code.md
1. documentation: each change that adds or changes a feature or a component
   updates the documentation in the same change: README.md (current status,
   usage), docs/features.md, and each matching document under docs/
   (protocol, storage, threat model, standards). each program parameter (a
   flag of `im`, `im-gui`, `imd`, or a server setting) has its default and
   an example in README.md and in the matching document under docs/.
1. backlog: read `docs/backlog.md` by its outline
   (`rg -n '^#' docs/backlog.md`) at the start of each stage or plan and
   before each merge to `master`. remove the done items. tell the owner
   each item that is a defect or that the current work touches. write each
   new finding that is out of the current task into it in the same session.

# navigation

do not read whole directories. read only the lines that the task needs.

1. find a symbol: `rg '^Name\t' tags`. if the result is missing or old, use
   `rg -n Name crates` or run `ctags -R --languages=Rust crates`.
1. see a file outline before you read a large file:
   `rg -n '^\s*(pub )?(fn|struct|enum|trait|impl)\b' FILE`. then read a
   line range.
1. see a document outline first: `rg -n '^#' FILE`. then read one section.
1. test one crate: `cargo test -q -p CRATE 2>&1 | tail -n 30`. test the
   full workspace only before a commit.
1. keep checks proportional to the change. for documentation-only changes,
   check markdown, line lengths, links, and the diff. do not build Rust or
   run code tests. a commit alone does not require them.
1. do not start a subagent for a search that `rg` or `tags` can do.
1. generated files are blocked for file reads: `target/`, `.cache/`,
   `.superpowers/`, `docs/evidence/runs/`, `Cargo.lock`, and `tags`.
1. features and their code: `docs/features.md`. read it first to find the
   files, rules, and tests of a feature; update it with the feature.
1. current status: README.md, section "current status". `docs/handoff.md`
   describes the project before the code existed. do not use it as the
   current state.

| area | start here |
| --- | --- |
| profiles and storage | `crates/im-core/src/vault.rs` |
| verification code, symbols | `crates/im-core/src/identity/` |
| MLS and chat crypto | `crates/im-core/src/mls.rs`, `chat_crypto/` |
| group MLS: commits, leave | `crates/im-core/src/chat_crypto/group.rs` |
| client API | `crates/im-core/src/client.rs`, `client/{state,sync}.rs` |
| client groups, invitations | `crates/im-core/src/client/group.rs` |
| group join attempt | `crates/im-core/src/client/join.rs` |
| group code format | `crates/im-core/src/group/contact.rs` |
| deletion, names, chain | `im-core/src/client/{delete,names,chain}.rs` |
| chat identity, contact codes | `crates/im-core/src/group/` |
| group state, rules | `crates/im-core/src/group/{extension,rules}.rs` |
| wire types and frames | `crates/im-wire/src/lib.rs` |
| TCP and pinned TLS | `crates/im-net/src/{tls,connector,mailbox}.rs` |
| log service | `crates/im-server/src/lib.rs` |
| server executable | `crates/im-server/src/main.rs` |
| GUI: model, views, platform | `crates/im-gui/src/{model,views,platform}/` |
| terminal view | `crates/im-tui/src/view/` |
| keys and event loop | `crates/im-tui/src/{keys,app}.rs` |
| composer | `crates/im-tui/src/composer.rs` |
| input history | `crates/im-tui/src/history.rs` |
| commands and state | `crates/im-app/src/{commands,state}.rs` |
| worker thread | `crates/im-app/src/worker.rs` |
| options and logs | `crates/im-cli/src/` |
| product name, paths | `crates/im-core/src/{brand,paths}.rs` |
| tests across crates | `crates/im-evidence/tests/` |
| GUI check with live data | `tools/gui-stand/README.md` |
| open work | `docs/backlog.md` |
| terminal proof | `scripts/prove_first_chat.py` |
| protocol, storage, threats | `docs/{protocol,storage,threat-model}.md` |
| design and open questions | `PROJECT.md` (read by section) |

# git

1. commit messages: one line summary, after empty line: short description,
   then bullet list with *why*, not only *what* was changed. line length <=
   75
1. README.md should be updated on each significant changes
