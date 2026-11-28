# responsive client implementation plan

## goal and scope

iOS keeps accepting input and local commands while a gateway is slow,
offline, or recovering. every network action has a visible pending state
and an outcome. iOS is the first rollout. the profile and transport
boundaries belong in the shared client. desktop and terminal callers keep
their entry points through the migration.

this is a proposed implementation plan. the runtime choice and latency
targets below are proposals for review. the existing release scenarios
remain the acceptance baseline.

## current path

[`Session::perform_in`](../../../crates/im-app/src/session.rs) queues
commands without waiting for the worker. the worker in
[`worker.rs`](../../../crates/im-app/src/worker.rs) runs synchronous
mailbox calls, background sync, and local commands on one thread. starting
sync early after Send reduced idle delay. a request already in flight can
still hold local writes. the sync pass in
[`sync.rs`](../../../crates/im-core/src/client/sync.rs) mixes outgoing
writes, reads, group changes, access refresh, and own-device work.
[`state.rs`](../../../crates/im-app/src/state.rs) also searches message
history synchronously. the iOS feed and sidebar rebuild derived rows on
updates. measure both paths independently.

an unlocked Debug simulator build with the scroll fixture used about 23% of
one Mac CPU core over 13 seconds without input. the stack sample put most
active work in the profile worker's regular sync, including repeated
SQLCipher reads and JSON decoding in `State::load`. Instruments could not
record a trace on the phone over Wi-Fi. inspect `read_log` first. an empty
fetch still loads and saves the profile state. any fast path must keep the
retention and group chain settlement checks.

## proposed design

- one profile worker owns the open vault, SQLite transactions, and MLS
  state. local commands run in order and publish results as soon as they
  commit. database, password derivation, and large projection work stay off
  the UIKit thread. the profile worker holds its transactions only while
  doing local work.
- a separate async transport loop owns DNS, connections, TLS, request
  deadlines, and retries. use bounded per-gateway work and fair service
  across gateways. ordered operations on the same log keep their
  dependencies. network results become commands to the profile worker.
- split each network operation into local preparation, a transport request,
  and local completion. the transport receives owned request data and
  returns a result tagged with the operation, the gateway, and the current
  profile session. it receives only the credentials and request data needed
  for that operation. it has no vault or MLS handle.
- keep existing wire types, pinned TLS, and delivery guarantees. prepare
  outgoing ciphertext and save its stable record identity in the same
  transaction as history. lost replies retry the same stored record. each
  completion checks the current operation, log, and profile before changing
  state. a snapshot delay cannot turn an accepted write into a failed send.
- use the existing UIKit and GPUI lifecycle. the UI submits commands and
  renders pending, saved, accepted, received, or failed state. discard
  search and projection results for old input, views, or locked profiles.
  use the existing poll bridge initially and measure it before changing how
  the UI wakes.

moving the whole current sync pass to a separate task still leaves it
holding the profile for the duration of that pass. splitting at the mailbox
request boundary gives the profile worker a chance to handle local work
while the request is pending. an async runtime such as Tokio with an async
rustls adapter is the proposed transport implementation. confirm the iOS
target build and dependency cost in stage 2.

## stages and verification

### 1. establish a baseline and a fault fixture

- [x] extend the real TLS fixture in
      [`shared_profile.rs`](../../../crates/im-evidence/tests/shared_profile.rs)
      so it can pause a background fetch reply and release it on demand.
      use two registered gateways. keep the fixture out of the release app.
- [x] add a test that stalls a network request, submits two messages, and
  checks that both local writes complete while the gate stays closed.
  extend the phone send test in
  [`shell.rs`](../../../crates/im-gui/src/views/shell.rs) to prove the
  composer remains usable and each result updates the matching bubble.
- [ ] record tap to bubble, tap to local commit, commit to first network
      attempt, and attempt to server acceptance separately. exercise a
      large local history, an online gateway, and a stalled gateway. record
      counts and durations without logging chat text, tokens, or peer
      identifiers.

baseline from the current branch on macOS:

- with a fetch reply held, the interface model has two previews and the
  read-only vault has zero new messages. the healthy gateway does not
  deliver the second message. both writes and delivery recover after the
  gate opens, and reopening the profile keeps both messages.
- `stalled_fetch_probe_recovers_and_keeps_the_writes` passes.
  `sends_are_saved_and_the_other_gateway_delivers_during_a_stalled_fetch`
  fails on the current worker as expected. it is ignored in normal runs
  until the split worker can pass it.
- median model calculation times over five runs in a macOS debug build with
  synthetic messages are below. these measurements exclude rendering and
  are not input latency on an iPhone.

| messages in the selected chat | feed rows | search | sidebar rows |
| --- | --- | --- | --- |
| 10,000 | 17 ms | 28 ms | 0.22 ms |
| 50,000 | 99 ms | 157 ms | 0.81 ms |

the large-history result puts feed projection and search first in stage 5.
measure both operations on iOS before setting a budget for the individual
stages of their update.

### 2. split the outgoing path

start shared transport changes from a base that includes the pipeline
changes. the active pipeline work already touches the mailbox adapter, the
sync pass, and the decoded state cache. retain ordered batch replies and
their request identifiers. batch independent reads. retry mutations with
their existing durable identity.

- [ ] extract local preparation and completion from
      [`sync.rs`](../../../crates/im-core/src/client/sync.rs). use the
      existing durable outbox in
      [`client/state.rs`](../../../crates/im-core/src/client/state.rs) and
      the atomic write in
      [`client.rs`](../../../crates/im-core/src/client.rs). carry the
      existing record identity through retries and validate the completion
      in a vault transaction.
- [ ] add an async exchange in [`im-net`](../../../crates/im-net/) using
      the request contract in
      [`mailbox.rs`](../../../crates/im-core/src/mailbox.rs). check iOS
      compilation, pinned certificates, absolute deadlines, partial frames,
      cancellation, and reconnects using the existing network tests. keep
      an adapter for callers that still use the old path.
- [ ] route Send through the split path in
      [`worker.rs`](../../../crates/im-app/src/worker.rs). prove that loss
      of the append reply and a restart before its receipt produce one
      message on the recipient. run the direct chat and delivery tests in
      [`chat_view.rs`](../../../crates/im-evidence/tests/chat_view.rs) and
      the worker test for final refusal. do not enable both transports for
      the same outbox.

### 3. migrate background sync and test the iOS worker

- [ ] split reads and group sync in
  [`sync.rs`](../../../crates/im-core/src/client/sync.rs) and
  [`group.rs`](../../../crates/im-core/src/client/group.rs) into
  request and completion steps. revalidate cursor and group epoch in
  the profile worker before applying a reply. keep ordered commits and
  stable retry identities. migrate receipts, own-device sync, access
  refresh, grants, and balance reads before enabling the new worker.
- [ ] run the stalled-gateway test from stage 1. while one gateway is
  stalled, verify that a second gateway still sends and receives and
  both local sends are saved. test a late response after a chat is
  removed or the profile is locked and reopened. extend
  [`groups.rs`](../../../crates/im-evidence/tests/groups.rs),
  [`gateways.rs`](../../../crates/im-evidence/tests/gateways.rs), and
  [`devices_sync.rs`](../../../crates/im-evidence/tests/devices_sync.rs)
  for the migrated paths. also run the worker tests for locking and
  recovery.
- [ ] exercise the split worker in an iOS test build through
      [`lib.rs`](../../../apps/ios/rust/src/lib.rs) after both send and
      background sync use the split path. a rollback switches the driver at
      profile open. it uses the same persisted records and keeps one
      writer.

### 4. move user-initiated network actions off the profile worker

- [ ] migrate group creation, invitation and join, device linking, access
      actions, and network-dependent delete and leave through the same
      preparation and completion boundary. classify all
      [worker commands](../../../crates/im-app/src/worker.rs) by their
      local and remote steps. include unlock and setup, and keep profile
      opening usable offline when it needs only local data.
- [ ] make pending or retrying state specific to the operation. navigation,
  typing and other independent commands stay available. a network
  completion after navigation may update data. it may open a screen
  only while the original action still owns that navigation.
- [ ] exercise socket failure, cancellation, late completion and lock for
      each migrated workflow. after lock, stop new work, settle pending
      local writes, close the vault, and invalidate late network results.
      persist retryable work with its existing identity when the outcome is
      unknown. test unlock and lock on an actual device.
- [ ] make the split worker the default on iOS after the stalled-gateway
      and user-action tests pass. keep the compatibility driver available
      until the rollback check passes with a profile containing pending
      work.

### 5. verify UI latency and finish the shared migration

- [ ] measure idle CPU on a phone and compare representative profile sizes.
      count profile-state reads in an idle sync pass and avoid repeated
      reads where storage and sync rules allow it. compare idle and active
      CPU with the same build and workload after the change.
- [ ] profile history search, sidebar ordering, feed projection, and
      snapshot application under active typing and scrolling. start with
      [`state.rs`](../../../crates/im-app/src/state.rs),
      [`search.rs`](../../../crates/im-app/src/search.rs),
      [`feed.rs`](../../../crates/im-gui/src/views/feed.rs), and
      [`sidebar.rs`](../../../crates/im-gui/src/views/sidebar.rs). if a
      step exceeds the frame budget, move expensive work off the UI thread
      or make the update incremental. check query generations and keep
      selection and scroll position stable under updates.
- [ ] run the direct chat, group, device, offline recovery, and profile
      restart scenarios. verify in the simulator first, then on a phone
      with both a large profile and a deliberately stalled gateway. check
      the terminal and macOS GUI before removing their compatibility
      driver.
- [ ] update the feature map, storage and protocol notes where relevant,
  and release evidence for each stage. run full workspace verification
  at the final stage gate under the repository test rules.

## proposed acceptance targets

- on a test phone, tap to first bubble and input to visible text have a p95
  of at most 50 ms during a stalled gateway request. local Send commits
  have a p95 of at most 150 ms with healthy local storage. report workload
  size and device class with the numbers.
- with the response gated, both sends appear and reach the encrypted outbox
  before the gate opens. typing, scrolling, switching chats, and closing a
  sheet remain usable. another gateway can make progress.
- reordering, retries, and restart keep one delivered message per accepted
  send. temporary errors retain queued state. final refusals show the
  failure on the affected message.
- search results match the current query, unlock stays responsive, and a
  late network response from a locked profile cannot change the new view.

## links and references

- [iOS agent guide](../../../apps/ios/AGENTS.md)
- [current sync contention](../../backlog.md#a-running-sync-can-delay-local-ios-writes)
- [release checks](../../release.md#scenarios)
- [storage rules](../../storage.md)
