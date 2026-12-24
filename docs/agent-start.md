# agent entry index

this is an index of the existing maps. it does not repeat their contents.

## resume current work

read the local `.superpowers/CURRENT.md` first, if it exists. verify the
worktree, branch, HEAD, and dirty files with Git. use the checkpoint's next
action and evidence pointers. do not reconstruct the session from raw logs
when that checkpoint is sufficient. if no checkpoint exists, find the
active row in [the stage table][stages].

## choose one map

| question | entry |
| --- | --- |
| active stage and next step | [stage table][stages], then its plan |
| feature rules, code, and tests | [feature map][features] |
| module or executable location | [code map][code-map] |
| threads, connections, timers, and message path | [architecture][architecture] |
| people, devices, and their operations | [model][model] |
| iOS host and platform work | [iOS agent guide][ios] |
| defects and other open work | [GitHub Issues][bugs] and [feature backlog][backlog] |
| release scope and acceptance | [release][release] |

find a document heading with `rg -n '^#' FILE`, then read that section.
search a named symbol in the selected module. read its outline before a
large source file. do not read entire maps, directories, or logs to answer
a narrow question. retain only the evidence needed for the next decision.

## keep a small checkpoint

each change updates or removes its relevant agent information in the same
change. this includes guidance, module and feature indexes, and the local
checkpoint. remove obsolete paths, responsibilities, test names, status,
and next actions. do not leave conflicting versions for the next session to
resolve by scanning the whole codebase.

keep `.superpowers/CURRENT.md` within about 80 lines. replace stale summary
text instead of appending the whole history. include the active worktree,
branch and commit; current request; dirty work; the next bounded action;
passed checks with log pointers and code revision; remaining checks and
limits; and whether temporary processes are still running. keep secrets,
personal device details, and raw logs out of the checkpoint.

update it after a commit, a completed check, or a finding that changes the
next action, and before a handoff or context compaction. keep long ledgers
and logs separate in ignored work files. use supported compaction or a
fresh session from the checkpoint when the context becomes large. writing a
checkpoint alone does not mean that the active context was compressed.

## bound work and verification

reuse a passed check for the same code. repeat it only after a relevant
change, a failure, or an unresolved concern. the workspace gate still runs
once per stage under the repository test rules. a status question needs a
short state refresh, not new implementation, broad searches, or test runs
to produce the answer.

after two failed attempts without new evidence, stop repeating them. use
one small reference case to distinguish an app defect from an environment
limit. record the result and pending acceptance before expanding a stand or
a test matrix. broaden work only for an unmet requirement of the active
task. follow the approved review plan; do not add extra review passes or
agents for navigation.

## links and references

[stages]: superpowers/README.md
[features]: features.md
[code-map]: code-map.md
[architecture]: architecture.md
[model]: model.md
[ios]: ../apps/ios/AGENTS.md
[bugs]: https://github.com/crazybrake/tnom/issues
[backlog]: backlog.md
[release]: release.md
