# independent first-chat review

## reviewed candidate

a fresh read-only reviewer inspected the implementation from `9c70878`
through `e7f7034` against the approved design, contracts, implementation
plan, threat model, and user expectations. the reviewer did not change the
checkout or dispatch other reviewers.

the review identified no Critical findings and six Important findings. its
verdict was not ready to merge. the reviewer independently reproduced the
setup-order message loss using production libraries. it did not claim to
rerun the complete workspace or either complete platform proof.

the fixes below have focused regression evidence and passing integrated
results: 119 Rust tests and 81 real process checks on each platform. there
is one coordinated fix pass followed by tests, without a second independent
review of the fixes. no Important finding remains open.

## important findings and fixes

1. valid text arriving before setup acceptance was rejected and ACKed. the
   client now keeps authenticated text pending, rolls its ratchet back, and
   withholds ACK until setup is ready. the regression hides acceptance,
   delivers genuine text first, checks retained queue data, reopens the
   pending client, and then proves exactly one delivery.
2. per-socket-call timeouts allowed a slow peer to extend a request
   indefinitely. absolute deadlines now cover connection attempts, bounded
   DNS waiting, TLS handshake, partial reads and writes, flushes, and the
   complete request/response exchange. real-socket regressions exercise
   handshake trickles, frame trickles, response trickles, write
   backpressure, and deadline reset between distinct requests.
3. wrapped peer text could lose its attribution and look like a trusted
   history or status line. every wrapped and clipped message line now
   carries an immutable sender gutter. adversarial plain padding and narrow
   rendering tests preserve that attribution.
4. one sync attempted all queued failures and could occupy the profile
   worker for hours. sync now receives first, sets one outer network
   deadline, posts at most eight entries, stops on the first failure, and
   uses per-envelope backoff with fair retry progress. the regression
   queues 20 messages, observes one failed post instead of 40, and then
   saves a draft through the same client.
5. old history and long-message tails were inaccessible. conversation
   scrolling now exposes the full wrapped history, keeps a scrolled view
   stable when messages arrive, and supports returning to the newest text.
   tests cover old messages, long tails, Unicode drafts, resize, and
   bounded viewport allocation.
6. expiry, permission failures, and quotas appeared as network outages.
   typed service and local failures now reach the UI separately from
   transport state. per-chat delivery problems persist. known expired or
   rejected routes refuse new sends while keeping drafts and queued text.
   regressions cover healthy-connection status classification, quota
   wording, expiry, grant revocation, and encrypted-profile reopen.

the pending-text, retry-count, expired-send, status-classification,
slow-fragment, attribution, and history regressions were observed failing
before their fixes and passing afterward. the lost-response test now also
reopens the encrypted client between failed replies, proving the retry uses
persisted ciphertext rather than an in-memory cache.

the extended real-terminal proof also exposed a quadratic scan when
displaying the tail of a maximum-size Unicode draft. the 32768-byte test
took 1.99 seconds and failed its 250 ms responsiveness budget. reverse
UTF-8-boundary traversal now visits only the visible tail. the regression
passes, and the real UI accepts all 32768 bytes and exposes all 10000 wide
glyphs through history scrolling. the composer displays its byte count.

## deferred minor findings

- an authenticated queue owner can create arbitrarily many grants. a
  per-queue grant budget and a retained-tombstone budget are later
  hardening work. existing envelope and connection limits still apply.
- the vault byte API does not enforce UTF-8 passwords. the current UI
  supplies UTF-8 text. unlock does not validate the application schema
  early; later application access fails closed if tables are missing.

## scope rulings

the reviewer explicitly declined to judge the following areas. the executor
retains these decisions and their costs:

- general group administration, owner failover, and full fork recovery
  remain later work. this first-chat implementation is not a general group
  messenger.
- the expanded disconnect, loss, and reorder campaign remains later. the
  concrete first-chat loss was a required fix; no general reliability
  guarantee follows from its regression.
- seven-day grants and no renewal remain explicit PoC limits. accurate
  failure reporting is required now; indefinite operation is not proved.
- Tor, graphical and mobile clients, calls, files, and multiple devices
  remain later work. users cannot assume these features are available.
- password recovery and hostile whole-profile rollback detection remain
  excluded. lost passwords or restored valid old profiles are not solved.
- power loss, swap, dumps, hibernation, backups, and terminal recording
  remain deployment properties. application-file scans cannot prove them
  for arbitrary hosts.
- final platform evidence and bookkeeping remain the executor's work.
  missing evidence is not a passing result, and still blocks completion.

DNS resolution uses one resolver worker and four waiting jobs. an OS lookup
may outlive its caller; caller waiting remains bounded and retries cannot
create an unbounded number of resolver threads.

custom blocking transports must implement the deadline-aware connector and
channel methods. the nonblocking defaults support test channels. the future
Tor adapter must honor this contract too.

Linux also exposed small-packet delay in the short-budget positive test:
120 ms client idle plus a 92 ms RPC exceeded its unchanged 200 ms frame
budget. enabling TCP_NODELAY on both TLS sockets reduced measured RPCs to
0-1 ms and later frame reads to 124-126 ms. the native and Linux network
suites then passed with all deadline and idle limits unchanged.

the expanded test exposed driver defects too. a single intake-counter
sample was not evidence of the accepted message size. the final proof
submits raw and paced text separately and compares all 32768 bytes at the
recipient. pyte 0.8.2 also lacked CSI-S/CSI-T scrolling and mishandled
wide-cell overwrites. tested terminal-model repairs preserve real output
characters, scrolling margins, and cursor position. the driver waits for
output to settle before copying a page. seven standalone projection checks
and strict full-message equality guard these repairs; the driver does not
invent missing message data or read the client's database.

## links and references

- [approved design][design]
- [implementation plan][plan]
- [client regressions](../../crates/im-evidence/tests/direct_chat.rs)
- [network deadline tests](../../crates/im-net/src/tls.rs)
- [UI regressions](../../crates/im-tui/tests/view.rs)
- [actor status tests](../../crates/im-tui/src/worker.rs)
- [process evidence](03-first-chat.md)

[design]: ../superpowers/specs/2026-10-30-first-chat-design.md
[plan]: ../superpowers/plans/2026-10-30-first-chat.md
