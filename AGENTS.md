# common rules

1. project language: English (Simplified Technical English)
1. markdown docs see docs/rules/markdown.md
1. coding style see docs/rules/code.md
1. documentation: each change that adds or changes a feature or a component
   updates the documentation in the same change: README.md (current status,
   and the examples of usage when the main path changes), docs/usage.md
   (the reference), docs/features.md, and each matching document under
   docs/ (protocol, storage, threat model, standards). each program
   parameter (a flag of `tnom`, `tnom-gui`, `tnomd`, or a server setting)
   has its default and an example in docs/usage.md and in the matching
   document under docs/.
1. user documents: [ABOUT.md](ABOUT.md) tells a person what tnom does and
   what it does not do yet. a change that changes what a person can do,
   see, or must keep in mind (a feature, a limit, a platform, a release
   state) updates ABOUT.md in the same change, in plain words.
1. documents on time: the agent keeps each document of the project current
   with no reminder from the owner. before each commit, check which
   documents the change makes wrong (ABOUT.md, README.md, AGENTS.md, and
   docs/), and fix them in the same commit. before each merge to `master`,
   read the "current status" of README.md and ABOUT.md against the work of
   the branch. a stale text that the agent finds out of the task goes into
   the same branch as a separate commit, or into the backlog.
1. agent information: each change updates or removes the matching agent
   guidance, index entries, and local handoff in the same change. keep
   paths, module responsibilities, test names, status, and next actions
   current. remove obsolete information instead of appending a second,
   conflicting version. the next session must be able to find the changed
   area without scanning the whole codebase. see
   [the agent entry index](docs/agent-start.md).
1. plans: [`docs/superpowers/README.md`](docs/superpowers/README.md) is the
   start point: the order of the stages, the state of each, and the next
   step. update its table when a stage starts, ends, or merges.
1. backlog: [`docs/backlog.md`](docs/backlog.md) holds feature ideas,
   designs, and technical follow-ups without a plan. read its outline at
   the start of a stage and before a merge. defects go to GitHub Issues,
   not to a new local bug list. mixed review notes may keep design context;
   link any defect selected for work to its issue.
1. defects: [GitHub Issues](https://github.com/crazybrake/tnom/issues) is
   the source of truth for all bugs, including owner, review, and test
   findings. search open and closed issues before creating one. keep the
   symptom, affected client/build, reproduction, expected result, known
   cause, and evidence in the issue. label bugs `bug`. link commits and
   plans to the issue. distinguish implementation, automated checks, and
   owner acceptance; keep a live-device report open while its live check
   remains pending. close it after the matching check or owner acceptance.
   [`BUGS.md`](BUGS.md) is a migration link index only; do not add bug
   reports there or duplicate their status in the backlog. sanitize logs
   and never attach profiles, credentials, or invitation codes.
1. release: [`docs/release.md`](docs/release.md) gives the scope of the
   next release and its scenarios. read it at the start of each stage and
   before each merge to `master`: tell the owner which scenarios the work
   changes, and update the auto and live marks of a scenario only from a
   test that ran or a live check of the owner, with the commit. do not
   change the scope without the owner.
1. a module that is added, removed, or moved updates
   [`docs/code-map.md`](docs/code-map.md) in the same change.
1. what a chat, a person, and a device are, and which operations on them
   exist (add, remove, leave, link, move, rotate tokens), is in
   [`docs/model.md`](docs/model.md). read it before the design of a feature
   that adds, removes, or moves a person or a device, and build on the
   operations that exist. update it in the same change as such an
   operation.
1. how the system runs (processes, threads, connections, loops, timers, the
   path of a message, limits) is in
   [`docs/architecture.md`](docs/architecture.md). read it before a change
   of these things, and update it in the same change.

# tests

work on this machine is development, not CI. run the smallest set of tests
that can show a defect of the change. a slow run that shows nothing new
costs the owner time.

1. tests that bind a local TCP server need loopback networking in the
   execution environment. use an allowed test environment from the start.
   `Operation not permitted` at a loopback bind is an environment failure,
   not evidence of a code defect. inspect the failed call before changing
   code or repeating a broad run.
1. while you write code: one test by its name,
   `cargo test -q -p CRATE --test FILE NAME` or
   `cargo test -q -p CRATE --lib NAME`.
1. before the commit of a task: the tests that the task adds or changes,
   the unit tests of each module that it changes, and each test file that
   uses the changed code. [`docs/features.md`](docs/features.md) names the
   tests of a feature. do not run a full slow crate (`im-core`,
   `im-evidence`) for a change in one module.
1. a change of a shared form needs more: a wire type, the stored state, or
   a function with many callers gets the tests of each crate that uses it.
1. the full workspace,
   `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`, runs one
   time for a stage or a branch: before the final review and before a merge
   to `master`. it does not run for each task or for each commit.
1. at the end of a stage, the coverage run of [TESTING.md](TESTING.md)
   (`cargo llvm-cov --workspace`) can take the place of the full run: it
   runs each test too. update the table of TESTING.md with its result.
1. a plan step that says "the tests of the crates it touches" means the set
   of this section, not each test of each crate. a new plan names the test
   files of each task.
1. say in each report which tests ran and which did not, so that the owner
   knows what the result covers.
1. documentation-only changes: check markdown, line lengths, links, and the
   diff. do not build Rust or run code tests. a commit alone does not
   require them.
1. each long run starts with `caffeinate -i`: the Mac sleeps, and then a
   run of minutes takes hours.
1. disk: each run of one crate or one test file builds its own binaries,
   and `target/` grows by tens of GB. check `du -sh target` at the start of
   a stage; tell the owner before `cargo clean`.

# workspace

create worktrees only under this repository's `gwt/` directory. do not use
`~/.codex/worktrees` for this project. keep the original checkout intact.

eleven crates under `crates/`; [`docs/code-map.md`](docs/code-map.md) gives
each module in one line. the executables: `tnom` (crate `im-tui`),
`tnom-gui` (macOS only), and `tnomd` (crate `im-server`).

```sh
cargo build --locked --workspace
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
scripts/check-md.sh
```

GitHub Actions runs the same checks for each push and pull request
([TESTING.md](TESTING.md#checks-on-github)). a change of a workflow keeps
each action pinned to a commit and each tool to a version and SHA-256.
install the hook against secrets once in each clone (its worktrees share
it): `git config core.hooksPath scripts/hooks` (it needs gitleaks).

# navigation

start with [the short agent entry index](docs/agent-start.md). when
resuming work, read the local `.superpowers/CURRENT.md` checkpoint first,
if it exists, and verify its worktree and HEAD before using its evidence.

for iOS client work, start with [the iOS agent guide](apps/ios/AGENTS.md).

do not read whole directories. read only the lines that the task needs.

1. find a symbol: `rg '^Name\t' tags`. if the result is missing or old, use
   `rg -n Name crates` or run `ctags -R --languages=Rust crates`.
1. see a file outline before you read a large file:
   `rg -n '^\s*(pub )?(fn|struct|enum|trait|impl)\b' FILE`. then read a
   line range.
1. see a document outline first: `rg -n '^#' FILE`. then read one section.
1. do not start a subagent for a search that `rg` or `tags` can do.
1. generated files are blocked for file reads: `target/`, `.cache/`,
   `docs/evidence/runs/`, `Cargo.lock`, and `tags`.
1. `.superpowers/` holds the work files of a plan (ledger, task briefs,
   reports). read and write them; git ignores the directory, and it never
   goes into a commit.
1. modules: [`docs/code-map.md`](docs/code-map.md) gives the file of each
   module and the crate of each executable.
1. features and their code: [`docs/features.md`](docs/features.md). read it
   first to find the files, rules, and tests of a feature; update it with
   the feature.
1. current status: [README.md](README.md#current-status), section "current
   status". [`docs/handoff.md`](docs/handoff.md) describes the project
   before the code existed. do not use it as the current state.

| area | start here |
| --- | --- |
| how the system runs: threads, connections, sync, limits | [`docs/architecture.md`](docs/architecture.md) |
| chats, people, devices, and the operations on them | [`docs/model.md`](docs/model.md) |
| profiles and storage | [`crates/im-core/src/vault.rs`](crates/im-core/src/vault.rs) |
| verification code, symbols | [`crates/im-core/src/identity/`](crates/im-core/src/identity/) |
| MLS and chat crypto | [`crates/im-core/src/mls.rs`](crates/im-core/src/mls.rs), [`chat_crypto/`](crates/im-core/src/chat_crypto/) |
| group MLS: commits, leave | [`crates/im-core/src/chat_crypto/group.rs`](crates/im-core/src/chat_crypto/group.rs) |
| return of a person: the commit and its check | [`crates/im-core/src/chat_crypto/bring_back.rs`](crates/im-core/src/chat_crypto/bring_back.rs) |
| return of a person: the restored client | [`client/comeback.rs`](crates/im-core/src/client/comeback.rs) |
| return of a person: request, wait, answer | [`client/bring_back.rs`](crates/im-core/src/client/bring_back.rs), [`client/return_record.rs`](crates/im-core/src/client/return_record.rs) |
| client API | [`crates/im-core/src/client.rs`](crates/im-core/src/client.rs), [`state.rs`](crates/im-core/src/client/state.rs), [`sync.rs`](crates/im-core/src/client/sync.rs) |
| client groups, invitations | [`crates/im-core/src/client/group.rs`](crates/im-core/src/client/group.rs) |
| group join attempt | [`crates/im-core/src/client/join.rs`](crates/im-core/src/client/join.rs) |
| group code format | [`crates/im-core/src/group/contact.rs`](crates/im-core/src/group/contact.rs) |
| deletion, names, chain | [`delete.rs`](crates/im-core/src/client/delete.rs), [`names.rs`](crates/im-core/src/client/names.rs), [`chain.rs`](crates/im-core/src/client/chain.rs) |
| chat identity, contact codes | [`crates/im-core/src/group/`](crates/im-core/src/group/) |
| group state, rules | [`extension.rs`](crates/im-core/src/group/extension.rs), [`rules.rs`](crates/im-core/src/group/rules.rs) |
| wire types and frames | [`crates/im-wire/src/lib.rs`](crates/im-wire/src/lib.rs) |
| codes: envelope, voucher | [`envelope.rs`](crates/im-wire/src/envelope.rs), [`voucher.rs`](crates/im-wire/src/voucher.rs) |
| gateways, tokens, keys | [`gateway.rs`](crates/im-core/src/client/gateway.rs), [`tokens.rs`](crates/im-core/src/client/tokens.rs), [`keycheck.rs`](crates/im-core/src/client/keycheck.rs) |
| asks for access in a chat | [`crates/im-core/src/client/asks.rs`](crates/im-core/src/client/asks.rs) |
| own devices, link, transfer | [`devices.rs`](crates/im-core/src/client/devices.rs), [`transfer.rs`](crates/im-core/src/client/transfer.rs) |
| own data on each own device | [`own_data.rs`](crates/im-core/src/client/own_data.rs) |
| history of a chat, its storage | [`history.rs`](crates/im-core/src/client/history.rs) |
| move of the history to an own device | [`history_move.rs`](crates/im-core/src/client/history_move.rs) |
| backup: words, file, restore | [`backup/`](crates/im-core/src/backup/), [`client/backup.rs`](crates/im-core/src/client/backup.rs), [`key_copy.rs`](crates/im-core/src/client/key_copy.rs), [`kept.rs`](crates/im-core/src/client/kept.rs), [`restore.rs`](crates/im-core/src/client/restore.rs), [`im-app backup.rs`](crates/im-app/src/backup.rs) |
| saved messages | [`saved.rs`](crates/im-core/src/client/saved.rs) |
| tree of a large group out of its welcome | [`tree_object.rs`](crates/im-core/src/client/tree_object.rs) |
| VOPRF tokens | [`crates/im-token/src/lib.rs`](crates/im-token/src/lib.rs) |
| TCP and pinned TLS | [`tls.rs`](crates/im-net/src/tls.rs), [`connector.rs`](crates/im-net/src/connector.rs), [`mailbox.rs`](crates/im-net/src/mailbox.rs) |
| Tor: onion path, Arti, bridges | [`onion.rs`](crates/im-net/src/onion.rs), [`crates/im-tor/`](crates/im-tor/src/lib.rs), [`client/tor.rs`](crates/im-core/src/client/tor.rs), [`im-app tor.rs`](crates/im-app/src/tor.rs), [`deploy/tor/`](deploy/tor/compose.yaml), [server setup](docs/tor-server.md) |
| log service | [`crates/im-server/src/lib.rs`](crates/im-server/src/lib.rs) |
| server executable | [`crates/im-server/src/main.rs`](crates/im-server/src/main.rs) |
| server access, statistics | [`access.rs`](crates/im-server/src/access.rs), [`stats.rs`](crates/im-server/src/stats.rs) |
| server large objects, transfer log | [`objects.rs`](crates/im-server/src/objects.rs) |
| server connections on tokio, watch | [`net.rs`](crates/im-server/src/net.rs) |
| GUI: model, views, platform | [`model`](crates/im-gui/src/model/), [`views`](crates/im-gui/src/views/), [`platform`](crates/im-gui/src/platform/) |
| terminal view | [`crates/im-tui/src/view/`](crates/im-tui/src/view/) |
| keys and event loop | [`keys.rs`](crates/im-tui/src/keys.rs), [`app.rs`](crates/im-tui/src/app.rs) |
| composer | [`crates/im-tui/src/composer.rs`](crates/im-tui/src/composer.rs) |
| input history | [`crates/im-app/src/history.rs`](crates/im-app/src/history.rs) |
| commands and state | [`commands.rs`](crates/im-app/src/commands.rs), [`state.rs`](crates/im-app/src/state.rs) |
| worker thread | [`crates/im-app/src/worker.rs`](crates/im-app/src/worker.rs) |
| watchers: wait for news of a server | [`watcher.rs`](crates/im-app/src/watcher.rs), [`client/watch.rs`](crates/im-core/src/client/watch.rs) |
| options and logs | [`crates/im-cli/src/`](crates/im-cli/src/); no secret in a log: [`logs.rs`](crates/im-evidence/tests/logs.rs) |
| product name, paths | [`brand.rs`](crates/im-core/src/brand.rs), [`paths.rs`](crates/im-core/src/paths.rs) |
| tests across crates | [`crates/im-evidence/tests/`](crates/im-evidence/tests/) |
| GUI check with live data | [`tools/gui-stand/README.md`](tools/gui-stand/README.md) |
| schema versions, stored samples of releases | [`schema.rs`](crates/im-server/src/schema.rs), [`vault.rs`](crates/im-core/src/vault.rs), [`samples.rs`](crates/im-evidence/tests/samples.rs) |
| open work, defects | [feature backlog](docs/backlog.md), [GitHub Issues](https://github.com/crazybrake/tnom/issues) |
| terminal proof | [`scripts/prove_first_chat.py`](scripts/prove_first_chat.py) |
| protocol, storage, threats | [`protocol.md`](docs/protocol.md), [`storage.md`](docs/storage.md), [`threat-model.md`](docs/threat-model.md) |
| design and open questions | [`PROJECT.md`](PROJECT.md) (read by section) |

# git

1. commit messages: one line summary, after empty line: short description,
   then bullet list with *why*, not only *what* was changed. line length <=
   75
1. README.md is for people: a short status, principles, build, and examples
   of the main usage. the full reference of the programs is in
   docs/usage.md. update them with each significant change; put task rules
   and file maps in this file and in `docs/`, not in README.md.
1. the owner merges to `master` and pushes. do not merge, push, or rewrite
   history unless the owner asks.
1. do not commit `TODO.md`, `cont.txt`, `images/`, or `vouchers.txt`: they
   are the owner's work files, and vouchers are secrets.

# links and references

- [architecture: how the system runs](docs/architecture.md)
- [model: chats, people, devices](docs/model.md)
- [code map](docs/code-map.md)
- [usage: commands, options, settings](docs/usage.md)
- [testing](TESTING.md)
- [plans and designs](docs/superpowers/README.md)
- [feature map](docs/features.md)
- [markdown rules](docs/rules/markdown.md)
- [coding style](docs/rules/code.md)
- [backlog](docs/backlog.md)
- [defects](https://github.com/crazybrake/tnom/issues)
- [release](docs/release.md)
