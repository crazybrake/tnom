# source publication

## scope

the public repository publishes only `master`, with its complete reachable
history, including all merge parents, authorship, and dates. sanitize this
ancestry in a separate copy. other branches, remote-tracking refs, stash,
and service refs stay private. keep the original history and signatures
private and unchanged. do not squash the history into a root snapshot.

the owner is the author and committer of all project commits. normalize
those identity fields to the approved owner name and email, preserving
recorded dates and messages, including collaboration credits. sign every
rewritten commit with the owner's GPG key. these new signatures attest to
the reconstructed history at preparation time, not to historical signing
times. keep the private old-to-new commit map for verification.

publication preparation does not mark release 0.1 complete. the acceptance
scenarios and remaining defects stay in [release](release.md) and
[the owner defect list](https://github.com/crazybrake/tnom/issues).

## private audit

inspect tracked source, reachable historical text, commit metadata,
configuration examples, binary assets, and stored compatibility samples.
keep finding values, original-history backups, and scan reports outside the
public tree. only the owner's approved name and email and required
third-party attribution are retained as author identities.

separate operational secrets from synthetic examples. revoke or rotate an
exposed live credential before publication; deleting a value from Git
cannot invalidate copies elsewhere. do not put the finding itself into a
public backlog or commit message.

the repository rules exclude generated caches and lockfiles from direct
file reads. check dependency sources through locked package metadata and
review distribution artifacts through their owning tools. retain an honest
coverage record; text scans alone do not inspect encrypted data or pixels.

## stored samples and resources

keep compatibility samples made by the synthetic fixture generator. they
are not operator profiles. their known test password is intentional and not
an operational credential. verify them with
`cargo test --locked -q -p im-evidence --test samples`.

the two launcher images contain the app artwork. PNG metadata inspection
found no embedded owner identity; the iOS copy has timestamp metadata. the
earlier standalone input experiment is retired; current input checks remain
under [the iOS host](../apps/ios/AGENTS.md).

## export and verification

1. make and verify a private all-ref backup before filtering. inventory all
   published refs, commits, parent lists, dates, and current source trees.
2. use a separate mirror clone. remove private paths and sensitive values
   from all reachable revisions and messages. keep empty commits and
   degenerate merges so sanitization does not prune the development graph.
3. normalize author and committer identities, preserve dates, and sign all
   filtered commits in parent-first order. point the candidate's sole
   `master` branch at the signed preparation tip; include no other refs.
   retain the mapping privately; never modify original refs as part of this
   preparation.
4. compare commit counts, mapped parent lists, dates, messages, and source
   trees. check current-tree changes against the approved replacements.
5. repeat secret and personal-data checks over all reachable revisions and
   commit messages, plus binary asset and synthetic-fixture verification.
   generated exclusions and remaining limits must be recorded honestly.
6. verify every commit signature and Git integrity. make a fresh clone with
   no object alternates; verify it carries the same complete signed
   `master` ancestry and no private configuration or other refs.
7. review [licensing](licensing.md), the final diff, and the audit limits
   before the owner authorizes publication.

publish only the reviewed sanitized `master` branch. the candidate has no
push remote until the owner chooses the destination. do not push a backup,
a mirror of the original history, or the private finding files. after
adopting the sanitized repository, use its new hashes for future work;
merging an old unsanitized branch would restore the private ancestry.

## links and references

- [preparation plan](superpowers/plans/2026-12-12-publication-prep.md)
- [release](release.md)
- [licensing](licensing.md)
- [GitHub sensitive-data removal](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository)
