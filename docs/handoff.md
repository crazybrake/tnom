# design handoff

this file describes the project before the code existed. for the current
state, see the status section in the [README](../README.md).

## status

saved on 2026-10-30 at the owner's request. stop work after saving and
committing this handoff. resume when the owner returns.

the project is in architecture design, before M0 approval. there is no Rust
source code, Cargo workspace, installed project dependency, or test suite.
do not start implementation or scaffolding yet.

use superpowers for the design process, as requested by the owner. continue
brainstorming, then complete and review the design before writing the
implementation plan. the full design and the first milestone still need
owner approval.

## repository rules

- read the current `AGENTS.md` and `docs/rules/markdown.md` on return.
- write project documents in English, using simple technical language.
- keep Markdown lines at most 75 characters long and use markdownlint.
- start phrases with lowercase letters except names and the word I.
- the last document section must be `links and references`.
- commit after each completed design or development stage.
- commit messages need a one-line summary, a blank line, a short
  description, and bullets that explain why changes are needed.
- keep commit message lines at most 75 characters long.

## agreed direction

- use Rust for the shared client core and server.
- first deliver an ncurses terminal client for Linux and macOS, with the
  server needed for actual messaging.
- show a chat list, select or create a chat, then open the conversation to
  read and compose messages.
- later deliver a macOS GUI, then an iPhone app, using the shared core.
- design the transport boundary now. implement Tor as a later stage.
- support direct and group chats with MLS. evaluate OpenMLS; the exact
  release and integration are not selected.
- use a conventional store-and-forward server first. the server has no
  message plaintext, private client identity keys, or MLS group secrets.
- provide durable offline delivery, retries, deduplication, and recovery.
- use one stable identity per user in the first version.
- use one incoming queue per client for all chats, with separate read and
  write permissions. shared-queue traffic correlation is accepted.
- keep identity, queue ID, and transport endpoint separate.
- do not require phone numbers or a public user directory.

## encrypted storage

the owner requires that nothing sensitive is stored on disk in plaintext.
this covers history, drafts, contacts, chat metadata, identity and MLS
keys, delivery state, connection settings, logs, temporary files, journals,
and backups. the server storage design must also meet this requirement.

the portable client design uses a password to unlock local storage. keep
the random database key encrypted under password protection. do not store
the password or the unwrapped database key. do not depend on Apple
Keychain, since the terminal client must also work on Linux.

SQLCipher was proposed and researched, but it is not an approved dependency
choice. its encrypted page and journal support does not cover all file
outputs automatically; temporary stores need explicit configuration. MLS
state and application records need a shared crash-safe write boundary.

the OS can persist memory through swap, hibernation, or dumps. terminal
session recording is another boundary. the environment requirements and
limits of the no-plaintext-on-disk guarantee are not yet resolved. do not
claim that database encryption alone satisfies the entire requirement.

## accepted contact flow

1. Alice creates a one-time invitation and shares it with Bob outside the
   messenger.
2. Bob selects the new-chat action and imports the invitation text.
3. the clients validate setup data and establish the contact and chat.

creation and use of the invitation express consent. no second contact
approval is required. invitation fields, expiry, revocation, one-time-use
enforcement, return delivery data, and offline setup remain to be designed.

an invitation can be forwarded before use. its holder is not automatically
verified as the intended real-world person. do not confuse consent to
communicate with key verification.

## latest discussion: visible key verification

the owner requires a visible check against key substitution in every
client, including ncurses, similar to the visual codes used in chat calls.

we explained that users compare a cryptographic value through another
trusted channel or in person. comparing it only inside the chat being
checked does not provide an independent check. the owner asked to confirm
this point, received that explanation, and asked to continue.

the proposed display has three states: unverified, verified, and key
changed. text and symbols must preserve the meaning without colors.
numbers, emoji, colors, and later QR codes were discussed; the exact format
and code derivation are not approved.

each user would record a successful comparison locally against the exact
keys checked. a connection to the server alone must never set the peer's
status to verified. verification records belong in encrypted local storage.
changes of identity keys and group membership need explicit handling;
checking one contact does not check all members of a group.

the most recent technical research confirmed that MLS credentials need
application-level identity validation. OpenMLS BasicCredential does not by
itself prove the binding between a real contact and a signing key. that
binding must be checked when joining and processing group changes. no
library versions or cryptographic algorithms were selected from this
research.

## exact point to resume

the sending policy is unanswered. the question was whether to allow
messages before the first independent key comparison, with an unverified
status, or to require comparison before the first message.

also decide what happens when a previously verified identity key changes.
do not silently treat an unanswered policy question as owner approval. the
manual verification details discussed after the last commit are preserved
here; they do not yet have an accepted ADR.

after settling verification, continue with group membership authority, MLS
commit ordering, binding identities to credentials, and atomic storage
updates. other open questions are listed in `PROJECT.md`.

important unresolved details include queue write credential distribution
and revocation, group fan-out, server admission controls, quotas,
retention, server unlock, backups, device loss, and the first demo scope.
multiple devices per identity are not approved for the first version.

## existing commits and verification

- `52c6db9`: initial requirements, repository rules, and single-client
  incoming queue decision.
- `b46388b`: one-time invitation contact flow and its ADR.
- `dc82fe8`: visible key verification requirement in `PROJECT.md`.

the worktree was clean before this handoff. the documents passed
markdownlint and the 75-character line check before their commits. there
are no implementation tests to run yet.

use `markdownlint PROJECT.md docs/handoff.md docs/adr/*.md` for the design
documents, and `git diff --check` for whitespace. the current `AGENTS.md`
has two top-level headings; previous checks disabled only MD025 for that
file without changing the owner's instruction text.

## links and references

- [project draft](../PROJECT.md)
- [repository instructions](../AGENTS.md)
- [Markdown rules](rules/markdown.md)
- [queue decision](adr/0001-single-client-inbox.md)
- [invitation decision](adr/0002-one-time-contact-invitations.md)
- [MLS credentials](https://www.rfc-editor.org/rfc/rfc9420#section-5.3)
- [OpenMLS credentials][openmls-identity]
- [OpenMLS credential validation][openmls-validation]
- [SQLCipher design](https://www.zetetic.net/sqlcipher/design/)
- [Signal safety numbers][signal-keys]

[openmls-identity]: https://book.openmls.tech/user_manual/identity.html
[openmls-validation]:
  https://book.openmls.tech/user_manual/credential_validation.html
[signal-keys]: https://support.signal.org/hc/en-us/articles/360007060632
