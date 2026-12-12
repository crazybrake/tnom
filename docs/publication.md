# source publication

## scope

the public repository starts from a reviewed source snapshot with one root
commit. the original development history stays private. do not push the
old repository, its backup, or its old refs into the public repository.
historical commit identifiers in dated documents refer to the private
pre-publication development history and are not public Git links.

publication preparation does not mark release 0.1 complete. the acceptance
scenarios and remaining defects stay in [release](release.md) and
[the owner defect list](../BUGS.md).

## private audit

inspect tracked source, reachable historical text, commit metadata,
configuration examples, binary assets, and stored compatibility samples.
keep finding values, original-history backups, and scan reports outside
the public tree. only the owner's approved name and email and required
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
are not operator profiles. their known test password is intentional and
not an operational credential. verify them with
`cargo test --locked -q -p im-evidence --test samples`.

the two launcher images contain the app artwork. PNG metadata inspection
found no embedded owner identity; the iOS copy has timestamp metadata.
the earlier standalone input experiment is retired; current input checks
remain under [the iOS host](../apps/ios/AGENTS.md).

## export and verification

1. export only reviewed tracked files from the preparation commit. never
   copy the working directory wholesale or include ignored local files.
2. start a new Git repository in the export. do not copy `.git`, alternates,
   remotes, Git notes, reflogs, or Git bundles from the original repository.
3. compare the export's path list and file bytes with the reviewed source.
   reject symlinks escaping the export and unreviewed submodules.
4. repeat secret and personal-data scans on the export and its root commit.
   verify any narrow synthetic-data exception rather than suppressing a
   directory of tests or documentation.
5. verify that the new repository has one root commit and no inherited
   refs or remotes. check Git integrity and test from a fresh clone.
6. review [licensing](licensing.md), the final diff, and the coverage limits
   before the owner authorizes publication.

never use a mirror push or publish a bundle of the private history. after
adopting the public repository, move future changes by reviewed patches;
merging an old development branch would restore its ancestry.

## links and references

- [preparation plan](superpowers/plans/2026-12-12-publication-prep.md)
- [release](release.md)
- [licensing](licensing.md)
- [GitHub sensitive-data removal](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository)
