# publication preparation for 0.1

## approved scope

the owner approved isolated publication preparation on 2026-12-12.
the later correction requires complete history and an owner GPG signature
on every rewritten commit, not a one-commit snapshot. publish only
`master` and its complete ancestry; keep every other ref private.
keep the original repository and its full history private. use MIT for
original project work, retaining the owner's name and email. keep required
third-party notices. do not publish, merge, tag a release, or replace the
original repository in this stage.

## constraints

- private findings and replacement values stay outside tracked files.
- no live credentials, profiles, device identities, or signing material
  enter the public snapshot. preserve synthetic compatibility fixtures.
- do not remove storage migrations, protocol compatibility, or security
  checks as obsolete code without evidence and focused regression tests.
- iOS and Android store review is a separate gate; iOS remains outside 0.1.
- generated paths excluded by the repository rules are not read by the
  text audit. record these limits, and check dependency sources through
  package metadata and distribution files through their owning tools.

## tasks

### task 1: private baseline and publication audit

make and verify a private all-ref Git bundle. inventory the current tree,
reachable historical text, metadata, and binary assets. classify findings
locally. keep known development fixtures separate from operational secrets.

validation: verified bundle, private coverage and finding inventory, and
no private values printed or added to tracked reports.

### task 2: MIT and distribution obligations

add the unmodified MIT grant with the owner's copyright. declare MIT in
all original package manifests. inventory exact runtime dependencies for
macOS, Linux, and iOS, plus bridge programs and resources. retain upstream
license texts and document store-specific gaps without promising approval.

validation: parse all manifests, compare package metadata, inspect notices,
and check Markdown and links. no Rust tests for license-only edits.

### task 3: sanitize the current tree and check obsolete code

replace private examples with portable instructions. keep personal build
configuration ignored. remove only proven obsolete code or tooling, with
the tests of each changed module and caller. update the feature and module
maps when code changes. record candidates that are unsafe to remove.

validation: repeated redacted scan and diff review. if Python build tools
change, run their existing named tests. if Rust code changes, name and run
its focused tests before the final one-time workspace run.

### task 4: reviewable public snapshot

make a private mirror backup, then prepare the complete `master` ancestry
without pruning commits. keep all other refs out of the candidate. normalize author and committer to
the owner, preserve dates and graph topology, and sign every commit with
the owner GPG key. include no private configuration, backup, finding file,
or ignored work file. do not push it. preserve the original privately.

validation: compare mapped commit counts, parent lists, dates, messages,
and reviewed tree changes; verify every GPG signature, only one `master`
ref, no alternates or push remotes, and Git integrity.
perform a fresh-context whole-branch review before declaring this stage
complete. leave unresolved blockers explicit in the report.

## release checks

scenario marks change only from executed tests at a known source commit.
publication preparation does not close the owner-reported live defects.
run the full workspace once if this stage changes Rust behavior; do not
repeat it for documentation, license metadata, or text redaction alone.
checks from a snapshot use a shared or temporary build target, with
`caffeinate -i`, to avoid duplicating build artifacts.

## links and references

- [release](../../release.md)
- [plans](../README.md)
- [feature map](../../features.md)
- [code map](../../code-map.md)
