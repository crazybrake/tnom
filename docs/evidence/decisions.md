# execution decisions and limits

these are the executor's rulings from the first-chat plan ledger. they
record implementation choices, review scope, and the cost if a choice is
wrong. they do not replace the approved requirements.

## workspace and workflow

- use the existing directory on `poc/first-chat`, with no extra worktree.
  the costs are sharing the directory with the owner's editor and keeping
  commits outside master until a separate integration choice. the goal
  requires committed work and evidence; no merge or push was requested.
- extract task briefs and maintain the ledger directly when the skill's
  task parser requires uppercase headings that conflict with the project's
  lowercase Markdown rule. the cost is less script support.
- delegate independent network, queue, and UI files to separate owners; the
  executor verifies integrated results and commits. the same approach
  handles independent review fixes. the cost is interface integration,
  addressed by whole-workspace and real cross-platform process checks.
- use one fresh whole-branch review followed by a coordinated regression
  fix pass. the cost is that fixes are verified by tests and the executor,
  without a second independent review of the changed code.

## persistence and interfaces

- foundation-only tests do not exempt later service or UI behavior from
  acceptance. production clients must discard mutated MLS objects after
  failed transactions. the cost of omitting this would be invalid ratchets
  or false claims based only on test fixtures; the client regressions
  explicitly exercise that lifecycle.
- use one bounded encrypted JSON application record beside the real MLS
  tables, sharing the same connection and transaction. the costs are O(n)
  application updates and a 16 MiB serialized-record ceiling.
- use a sixth test-only crate, im-evidence, to avoid a production
  core/network/server dependency cycle. the cost is another test package.
- add optional, default-zero `fetch.after_position` to pass a full page of
  future-epoch packets without ACKing them. the cost is that a new client's
  extended request cannot use an older prototype server. update client and
  server together. queue position remains transport metadata.
- bound the client to 128 chats, 256 issued invitations, 1000 unsubmitted
  outbox entries, 10000 replay records, and 16 MiB application state. the
  cost is that long-running or high-volume use reaches these limits.
- keep seven-day grant and retention limits with no grant renewal yet. the
  cost is that indefinite chat operation is not available. expiry,
  permission, and quota problems must be visible now, and expired routes
  must preserve drafts while refusing new sends.
- bound DNS callers while allowing one resolver worker and four waiting
  jobs. an OS lookup can outlive the caller. the cost is reduced hostname
  availability if the OS resolver stalls, without unbounded thread growth
  or unbounded UI waiting. numeric IP endpoints bypass that worker.
- require custom blocking connectors and channels to honor deadlines.
  nonblocking defaults support test channels. the cost is that a future
  transport, including Tor, must implement this contract to avoid bringing
  indefinite waits back.

## evidence and scope

- treat historical RED logs as observations, not independent attestation of
  their creation time. committed tests, source changes, commands, and
  recorded results are the reproducible evidence. the cost of overstating
  this would be a false claim about development provenance.
- keep general groups, owner failover, and full fork recovery for the later
  group stage. the cost is that the first chat is not a general group
  messenger.
- keep the expanded disconnect, loss, and reorder campaign for later. the
  reproduced setup-order loss remains a required first-chat fix. the cost
  is that these passing tests are not a general delivery reliability
  guarantee.
- keep Tor, graphical macOS and iPhone clients, calls, files, and multiple
  devices for later work. the cost is that those features are unavailable
  in this deliverable.
- exclude password recovery and hostile whole-profile rollback detection.
  the costs are possible loss after a forgotten password and acceptance of
  a restored valid older profile.
- keep actual power failure, arbitrary swap, dumps, hibernation, backups,
  and terminal recording inside the deployment boundary. process-kill and
  application-file tests do not prove those host properties. the cost of
  ignoring this boundary would be overstated security on other hosts.
- retain final evidence and bookkeeping as executor responsibilities.
  compile-only Linux results and partial process runs cannot finish the
  goal. the cost of skipping this gate would be unproved delivery.

## deferred minor findings

- add durable per-queue grant and retained-tombstone budgets in later
  hardening. authenticated owners can currently grow these records beyond
  the existing pending-envelope bounds.
- validate the application schema earlier during vault unlock. current
  missing-table access fails closed later.
- enforce UTF-8 at the byte-oriented vault password API. current terminal
  input is already UTF-8.

## links and references

- [review findings and fixes](review.md)
- [terminal and platform evidence](03-first-chat.md)
- [client evidence](client.md)
- [implementation plan][plan]
- [approved design][design]

[plan]: ../superpowers/plans/2026-10-30-first-chat.md
[design]: ../superpowers/specs/2026-10-30-first-chat-design.md
