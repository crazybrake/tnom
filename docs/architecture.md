# how the system runs

## status

this document describes how `tnomd` and the clients run: processes,
threads, connections, the sync cycle, the path of a message, the storage,
and the limits. it is the state of the branch `feat/async-io` (async I/O,
part 1) on 2026-12-02. each change of these things (a thread, a connection
model, a loop, a timer, a limit) updates this document in the same change
([AGENTS.md](../AGENTS.md)). the format of the frames is in
[protocol.md](protocol.md), the stored data in [storage.md](storage.md),
the modules in [code-map.md](code-map.md).

## the parts

- `tnomd` (crate `im-server`): the log service. it keeps logs of encrypted
  records, join boxes, and the data of access. it reads no message: each
  record is MLS ciphertext or a sealed self event.
- the clients: `tnom` (terminal, crate `im-tui`), `tnom-gui` (macOS, crate
  `im-gui`), and the iOS app (`apps/ios`, GPUI Mobile, the same crates).
  each one runs the same core.
- the core: `im-core` (the `Client`: MLS, the vault, the sync pass),
  `im-net` (TLS with a pinned key, the mailbox), `im-wire` (the frames),
  `im-app` (the session of a screen and the worker thread).

## the server

at start, `tnomd` refuses a database of a newer schema version and takes an
older one to its version (`schema::migrate`, [storage.md](storage.md)).

one process on a multi-thread tokio runtime (`run_async` in
`crates/im-server/src/main.rs`, the connection layer in
`crates/im-server/src/net.rs`):

- the accept loop, the TLS handshake (tokio-rustls, at most 10 s), and each
  connection are tasks, not threads. a connection waits for its next frame
  with no CPU; with no frame for `--idle-timeout` (default 120 s) it
  closes.
- at most `--max-connections` (default 10000) connections at one time; the
  next one is closed at once (`connection limit reached` in the log).
- the same loop waits for the signals (SIGTERM and SIGINT stop, SIGHUP
  opens the log file again, SIGUSR1 writes counters to the log) and writes
  `stats.json` each `STATS_EVERY` (60 s). nothing polls.

each request runs in the blocking pool of tokio (`spawn_blocking`) under
one global lock: `Arc<Mutex<QueueService>>`. so the server still handles
one request at a time, as one transaction of its vault (SQLCipher); a
request costs 0.3 to 1 ms (`spent_us` in the log of `tnomd -v`). no lock is
held across an `.await`.

`watch` waits out of the lock: the task puts a waiter on the watched logs
(`Notices`), runs the check of `QueueService`, and with no news waits for a
wake, the end of its wait (at most 60 s), or the close of the client. after
each request the task takes the logs that it wrote
(`QueueService::take_written`) and wakes their waiters. a waiting `watch`
costs a task and a little memory, no CPU (500 waiting watches run no
request: `five_hundred_waiting_watches_run_no_request`).

`Notices` also counts the writes (an epoch) and keeps the epoch of the last
write of each log. each connection keeps the epoch at the start of its last
`watch`; a log written after it is news for the next `watch`, so a write
that moves no log number between two watches is not lost
(`a_delete_between_two_watches_wakes_the_next`). the first `watch` of a
connection answers at once with each log. the write of a reply has the same
limit as a read (`--idle-timeout`), so a client that does not read frees
its task (`a_client_that_does_not_read_is_closed_at_the_idle_timeout`).

## the connections of a client

- the client keeps one TLS connection to each gateway of its profile,
  opened before background sync in app workers or at first use by a direct
  core caller, and kept while it works (`Mailboxes` in
  `crates/im-core/src/client/gateways.rs`). the TLS key of the server is
  pinned; the profile holds the pin.
- some requests go on a new connection of their own (`Mailboxes::apart`),
  so that the server cannot link them by the connection, for example the
  redeem of a right.
- a request has a deadline (`TIMEOUT`, 10 s, in
  `crates/im-net/src/deadline.rs`); a gateway that fails or answers
  `unavailable` is skipped for the rest of the pass.
- `Mailbox::request_many` writes several frames and then reads the replies
  (pipelining), so the fetches of one pass to one gateway wait one round
  trip, not one for each log.
- all network calls of the client block: rustls over a blocking
  `TcpStream`. the client core has no async runtime; the server does
  (tokio).
- app workers start independent transport dials before background sync.
  each endpoint and pin has one pending normal dial; private operations use
  a separate, consume-once stream. the pass skips unfinished dials without
  sending an RPC, then wakes when a dial completes. a direct server can
  confirm its own response while Tor is still connecting. RPCs, profile
  transactions, and their results remain serialized.
- dial failures use per-connection exponential backoff from one to thirty
  seconds. explicit Send bypasses its own server's dial backoff. pause
  cancels pending children and clears open mailboxes and confirmation;
  resetting the parent cancellation cannot revive a cancelled child.
- the address of a gateway decides its path (`connect_cancellable` in
  `crates/im-net/src/tls.rs`). an onion host goes to the `OnionDialer` of
  the connection, with a deadline of at least `BOOTSTRAP_WAIT` (60 s); the
  direct dialer and the resolver refuse it. with no dialer, or before Tor
  is ready, the connect fails with `TorNotReady`, and the gateway shows
  "waiting for Tor" for that pass.
- the Tor of a client is Arti (`crates/im-tor`), on its own tokio runtime
  with two threads, made on the first connection to an onion host of an
  unlocked profile. its bootstrap runs in a task; a dial waits on a std
  channel with the deadline. a Tor stream becomes a `TcpStream` through a
  loopback pipe (`pipe.rs`): a listener on `127.0.0.1:0` takes only the own
  connect, and a task copies both ways. each gateway is its own isolation
  group (`host:port`). Arti uses vanguards-lite for onion circuits (the
  `vanguards` feature). a bridge program (`lyrebird`, `snowflake-client`)
  is a child process of Arti on desktop. iOS uses in-process IPtProxy
  listeners and unmanaged Arti transports on ephemeral loopback ports. the
  worker starts these off the UI thread; native setup uses a serial queue.
  a lease binds stop to its generation, including constructor failure
  cleanup. IPtProxy retains one controller for one state path; an upstream
  dial may finish after stop (see the backlog).
- the worker holds the Tor (`crates/im-app/src/tor.rs`): a new bridge
  choice stops it, and the next onion connection starts it again; lock and
  quit stop it. a stop waits until the tasks of that Tor end and its client
  is gone, at most 5 s (`STOP_WAIT`): the old Arti holds the lock of
  `<profile>.tor/state`, and a new Arti with bridges cannot start without
  it ("Error setting up the guard manager"). a thread `tor-status` reads
  its state each 250 ms and sends `Event::Tor` when it changes.
- a sleep of the computer restarts Tor. Arti keeps its channels and
  circuits from before the sleep, which the relays closed, and each stream
  on them waits for its timeout (10 s), for hours. `tor-status` compares
  the wall clock with the monotonic clock, which stops in a sleep
  (`SleepWatch`); a gap of 30 s or more (`SLEPT_AFTER`) stops a running Tor
  (`Tor::restart`), and the next dial makes a new one with the same
  bridges. a dial that waits goes to the new Tor.
- a network pause (the iOS app in the background, or the end of its
  background check) sends `TorControl::Pause` the same way: Tor stops, and
  no dial makes a new one before the resume (`Tor::pause`). a bootstrap
  runs with no dial, so the cancellation of the dials alone does not end
  it. a lock during a pause sends the resume, because the next unlock
  starts with an active network.
- a retained open session returning to the foreground sends
  `TorControl::Resume` directly to `tor-status`, independently of the
  worker queue. the old dialer stops; the next dial uses the same bridge
  mode. repeated active notifications do not restart it. a simultaneous
  sleep-clock wake does not cause a second restart. this adds no UI-thread
  wait.
- a bridge choice does not wait for the pass of the worker: the session
  sends it to `tor-status` (`TorChoice`), which restarts Tor at once and
  off the UI thread, and the screens show it at once. a dial that waits in
  the old Tor ends and goes to the new one. a pass that waits for a Tor
  that does not work takes minutes (60 s for each connection), and before
  this the choice, the only way out, waited for the end of that pass. the
  worker then reads `Command::SetBridges`, checks and saves the choice, and
  does not restart Tor a second time (`Tor::applied_ahead`).

new-group and direct-code commands carry a gateway ID from the form to the
worker and core. the selected server is rechecked at each layer. implicit
creation is permitted only with one eligible server; the server of the
self-group log grants no default. no network call, thread, or timer is
added to rendering. group completion belongs to its requesting view,
including a result that no longer opens a chat after navigation. a closed
form does not consume that result as the result of a newer form.

native group creation uses the same token-bound UIKit navigation as group
Info. the creation view starts an explicit-server worker action; native
snapshots read only that view's result. UIKit keeps the title and server
choice while requests run. generated invitations bind to the session token
and created chat. closing the page suppresses late code presentation and
cancels automatic chat opening without undoing a completed group. new
server actions carry the pinned TLS fingerprint through the worker. legacy
storage slots are resolved from that key at execution. local unused server
removal rechecks chat and own-device bindings, clears local metadata in a
transaction, and forgets the cached connection. later sync passes exclude
the removed server. remembering a choice has a separate acknowledgment and
does not finish an in-flight group request. these local operations create
no network revocation, thread, timer, or own-device sync record.

## the worker and the screens

opening a writable client profile refreshes the derived own-name cache from
available ready-group MLS state. this local step precedes the first
snapshot and makes no network request. it prevents an old reader's saved
hint from surviving an update after the signed group state already changed.

native iOS Settings uses a toolkit-independent `SettingsFlow` in `im-app`.
it borrows the existing session and owns a separate view, flow token, and
profile generation. typed worker commands return a matching view/request
result without completing unrelated actions. closing a flow removes its
secret output; an outstanding command stays owned until its reply. lock
invalidates the generation. ordinary snapshots contain no password or link
code. the transitional iOS ABI reaches this adapter through the existing
bridge; only that host layer still needs GPUI. native navigation covers
shared input while session polling continues. the hidden main chat cannot
mark incoming messages read. list pages carry the flow and collection
revision, so a changed collection restarts its page and rejects an old
cursor. snapshots do not notify GPUI observers just because UIKit read
unchanged data.

the native host intercepts both Devices and header Status requests. its
source token binds the session generation and destination, so a stale
Devices source cannot open Connection. header entry pushes Connection
without an intermediate Settings page, so Back returns to its source. menu
entry retains the Settings hierarchy. the native host suppresses the old
GPUI Status sheet. desktop and standalone GPUI keep that sheet. the
Connection page is only a server list; onion details contain the bridge
controls directly. routing by server address is unchanged. native iOS
disables automatic bridge fallback once at session startup; an off
Snowflake switch must not enable itself later. the shared Tor controller
keeps automatic fallback enabled by default for other clients.

native Settings applies the existing saved theme to its host window before
navigation, then follows successful preference changes. inline server-name
edits remain open until their own request completes; errors keep the draft.
Reconnect uses a native table action row with a standard accessory spinner
and an outcome footer; there is no separate button overlay. native value
rows use the same trait-aware font and paragraph style for measurement and
display. status changes and Dynamic Type changes invalidate row heights
without animation; hidden pages defer that layout until shown. these
presentation updates do not issue new worker or transport commands.

native server details retain the selected pinned server key independently
of list pagination. removed keys produce a missing-server screen and cannot
select a reused storage slot. Reconnect is a typed worker request;
execution resolves the current key, drops only its cached mailbox and
health, resets that server's watcher, and schedules sync without changing
bridges, credentials, or chats. it does not interrupt an operation already
running on the shared worker. its pending worker request now spans the
actual sync pass. success requires confirmation from the selected server; a
temporary WaitingForTor keeps the request pending through the normal Tor
startup budget. cancellation on network pause finishes it as paused. the
native page correlates its spinner and retained outcome to that request, so
another settings completion cannot finish the indication. local-name
changes use the same stable key and the existing encrypted alias storage.

device authorization keeps a distinct form request and output owner.
cancelled child forms cannot display late results. a wrong password keeps
the form valid for an explicit retry. link output is read separately from
JSON and must match the owned worker result and the unexpired core code.
saved-password biometric reads use a background thread and a reply channel;
the host validates flow and form again before submission. transfer views
carry the destination leaf and computed progress, with no stored or wire
change. a system Devices request has a native entry source even without an
active chat; the real iOS host suppresses the old GPUI Devices surface.

native iOS theme persistence runs on one serial preference writer beside
`GuiSettings`. iOS identity preference writes use that writer too; no lock
is held during disk work. each submission has its own reply channel. the
host polls completion without waiting and applies a theme only after a
successful save. closed flows do not receive late errors. bridge choices
have a separate latest-request owner, so a waiting device operation does
not block the independent Tor control path or lose its own completion.

the worker sends `Event::Connecting(true)` before each `Client::sync` and
`Event::Connecting(false)` after it, including cancelled or failed passes.
`AppState::connecting` records this in-memory attempt boundary. a new open
or foreground resume also sets `connection_pending` until a new
`Event::Update` arrives, so iOS does not reuse the old online confirmation
while Tor reconnects. `Command::NetworkActive` carries an in-memory
foreground generation. the worker sends `Event::NetworkResumed` for that
generation after finishing older work and before its new pass. until the
matching acknowledgment arrives, late health updates cannot confirm the
connection and old attempt-start events are ignored. session pause clears
progress immediately; lock and stop clear it too. iOS combines the active
pass with per-server snapshot health. a normal sync of an online server
does not show Connecting. iOS renders the same Connecting label during
active attempts and retry waits, inside existing header space. Status
retains detailed reasons. fixed indicator slots and a single subtitle line
keep header geometry stable. the indication adds no network call, timer,
thread, stored field, or retry schedule change.

all clients use `im-app::sync_status` for per-server and history text.
mailboxes keep an in-memory map of gateways that answered a finished pass.
confirmation is bound to the endpoint and pinned key and is dropped on
local removal, so a reused gateway slot cannot inherit it.
`GatewayView::confirmed` distinguishes an unused gateway from a healthy
one; another gateway answering is not confirmation for it. foreground
refresh still takes precedence over this last confirmation. `HistoryView`
exposes a computed phase, the self-group gateway, known blocked local
chats, and authenticated part counts. pending chat arrivals or outgoing
chat transfers can hold history back. the primary can name the blocked chat
and an old peer, a read-only, or a no-proof reason from `TransferView`.
connection failure is shown separately and does not erase verified work.
`Client::history_received` is in memory only: a verified final part sets
it, and an explicit history request clears it. the in-memory
`history_request_pending` keeps an explicit request visible until its
verified result. queued primary requests stay visible before log creation.
reopening a profile cannot infer completion from an absent incoming
transfer. no wire or stored field, network call, timer, or scheduling rule
changes for this indication.

personal invitation jobs carry a view ID, form token, and pinned server
key. the worker resolves that key again before using the existing core
operation. a private pending owner keeps a dismissed request busy until its
own response arrives, without clearing another operation's busy flag. late
results adopt successful state without auto-selecting a chat, but only the
matching visible form can show the code or safe error. lock drops the form
and its output. this path leaves legacy desktop commands intact.

iOS personal invitations reuse the native participant ABI and navigation
coordinator. the form can open with no active chat; native fields stay on
the page while worker snapshots change. a consumed source token opens one
view-bound session. a failed handoff clears only that source. all creation
work stays on the worker; native views only submit values and show scoped
results. no timer or stored state is added by the new page.

`im-app` (`crates/im-app/src/worker.rs`) runs the core on one worker thread
for each open profile:

- the screen sends a `Command` on a channel; the worker runs it on the
  `Client` and sends an `Event` with a new `Snapshot` back.
- the worker waits for a command with a timeout of 100 ms and runs a sync
  pass (`Client::sync`) at once when a watcher wakes it, one second after a
  command, each second while a server of the profile answers with no
  `watch-v1` (or a join of this profile waits for its answer, or own work
  goes on over several passes: a new device that waits for its welcome, the
  request of a lost person that waits for its time (`waits_for_time`), a
  chat that moves to a new device, a move of history, or a watcher waits to
  connect again), after a pause of 1 s doubled up to 5 s, with a random
  part of up to a fifth, while a server does not answer, and else each
  `HEARTBEAT` (300 s). a failed pass runs again a second later, unless a
  server is down. a server that is down never makes a pass each second: the
  pass would load each other server (measured on 2026-12-03: one client
  with a down second gateway kept `tnomd` at 1 % of a core). a send pushes
  its text at once (`Client::push`).
- the watchers (`crates/im-app/src/watcher.rs`): after each pass the worker
  gives `Watchers::update` the targets of `Client::watch_plan`: for each
  server with `watch-v1`, each ready chat log, each log whose code waits
  for a join (the post comes to a box of that log), each log in which a
  restored client waits for its answer, and the self log, with its cursor.
  a watcher is one thread with a connection of its own
  (`Client::watch_mailbox`, a new connection as `Mailboxes::apart`) that
  sends `watch` with a wait of 60 s (deadline 70 s: a `watch` is the one
  request that is not cut at `TIMEOUT`, `im_net::request_deadline`) and
  wakes the worker on news (`Wake::News`) or on a failure (`Wake::Lost`).
  after a wake it waits for the next list; when the cursors did not move
  within a second, the next `watch` waits a pause of 1 s, doubled up to 5
  s, with a random part of up to a fifth, so that the clients of a server
  that comes back do not all connect at once. a lost watcher connects again
  after the same pause; until then the worker runs a pass each second, so a
  client hears news within about a second after a restart of its server. at
  lock the worker stops the watchers; a stop waits at most one `watch`, in
  the watcher thread.
- a restore (`Command::Restore`): when the file made a profile
  (`Restore.profile`: access to a server or a chat to come back into), the
  worker opens the client from the same vault with `show_opened`, as an
  unlock does. `Event::Ready` goes before the first pass, so the history
  shows while the servers are away. a file with no profile gives
  `Event::Restored`, and the setup goes on. when the open fails after a
  good restore, `RESTORED_LOCKED` says that the profile is there.
- the archives (`Backups`, `crates/im-app/src/backup.rs`): after an unlock,
  each hour, and after a new key or folder, the worker looks if an archive
  is due (7 days, or one hour when a new copy of the keys came). it takes a
  shared copy of the state (`Client::archive_job`), and a thread `backup`
  writes the file, so the worker and the sync go on. at most one is written
  at a time. a lock sets a stop flag and waits at most 2 s for the thread
  to remove its unfinished file. a failure stands in `Event::Backup`, and
  the next try comes after an hour.
- two profile notices travel in the `Snapshot`: `self_log_closed` (the self
  log refuses this device on 3 reads in a row; `OwnDevices::self_refusals`
  counts at most once for each read of the self log, and a good append or
  new tokens reset it) and `removal_lost` (a removal that another device
  won). after the worker sent the `Update` with `removal_lost`, it calls
  `Client::clear_removal_lost`, so that the app shows the notice once.
- the screen thread never calls the network or the vault
  ([coding style](rules/code.md), "waits and locks"). `tnom-gui` reads the
  events in a timer task each 16 ms (`Bridge::pump`); `tnom` reads them in
  its event loop (`POLL`, 40 ms, in `crates/im-tui/src/app.rs`).
- at quit, a client waits at most a bounded time (`QUIT_LIMIT`) for the
  worker, so that the drafts and the read markers go out.

the iOS participant screen uses a UIKit navigation stack above the retained
GPUI source. its Rust session binds a token to the current chat/member and
exports in-memory JSON snapshots through a bounded ABI. the existing host
poll refreshes native pages; actions recheck current permissions and route
to the existing session commands. verification also checks the bound code.
no new network loop, worker, or stored state is added. while covered, the
source accepts native editor cleanup but rejects messaging/menu actions. a
transient Feed gate suppresses automatic read receipts while covered;
return to the visible feed rechecks reading. it does not change saved
LastChat navigation state. Back restores the source focus, draft, and prior
keyboard state. lock, logout, chat switch, and participant removal
invalidate the native flow.

native group Info allows the existing confirmed Leave action after a
participant is removed. unlike membership changes, cleanup of a closed chat
does not require Ready. its row and command retain busy, duplicate, and
owner guards; the app and worker use the same leave path as the chat list.
this adds no network operation or wait on the UI thread.

on iOS, optional
[background notifications](ios.md#background-notifications) retain the open
worker and vault in memory. `Session::set_network_active` cancels network
waits immediately on pause; ordered `NetworkActive` commands stop watchers
or force a fresh sync on resume. cancellation resets on the session thread,
so a queued resume cannot reset a newer pause.
`Session::set_interface_active(false)` prevents read acknowledgements from
hidden GUI observers. the main phone view also checks the existing
`main_chat_visible` flag before dispatching MarkRead: a retained selection
behind the list cannot send read markers. explicit chat opening enables
visibility before retrying MarkRead. other windows remain independent;
desktop and terminal defaults remain active.

each chat snapshot derives its unread count and first-unread position from
incoming, undeleted texts after `read_seq`. receiving a deletion updates
those values without marking any other text read. the clients use the same
snapshot fields; no extra UI timer or network request is needed to reduce
the count.

the retained-screen gate allows one automatic device-authentication request
per real background cycle. a latch is set before requesting the OS prompt.
scene activation after refusal does not clear it. explicit Unlock rearms it
only when no request is in flight; actual background suspension resets it
and invalidates the outstanding context and generation.

UIKit covers the interface while inactive. after asynchronous startup,
rendering follows the active window scene; UIKit's application-wide state
can still be Inactive inside sceneDidBecomeActive. with the option off, it
closes the vault as before. with the option on, it pauses network work
until BGAppRefreshTask grants runtime. a 20-second timer and OS expiry
pause it again. in the background the host polls each second in place of
each 50 ms, and at the full rate only while a profile closes or a
background check runs. a hidden composer is cleared one time. foreground
authentication releases the cover and resumes ordinary sync. the
cold-launch task has no vault and completes without networking.
earliestBeginDate is nil, so there is no app-imposed start delay. the
20-second cap and cancellation remain; iOS decides each grant. there is no
persistent background service or fixed polling interval. the existing host
poll exports the notice policy's distinct unread incoming count to
UserNotifications. count changes update the icon badge, including zero
after reading; generic alerts carry the same count. no extra timer or
network loop is added. a closed profile retains the last known badge until
unlock; disabling notifications clears it.

on iOS, the existing geometry update caches a blank continuous-corner
contour when the window size, scale, or radius changes. moving chat and
Info surfaces extend to the full window, while padding keeps their contents
inside the safe area. the synchronous GPUI draw callback clips only the
moving surface's primitives to a shared physical-pixel stencil. it leaves
underlying screens and unrelated overlays available. plain solid quads use
clipped vertex bounds to avoid full-screen fragment work for each contour
band. styled quads retain their original geometry. the aligned last frame
and idle draws use the original scene. there is no app-content snapshot,
file write, network operation, or added timer in this rendering path.

iOS message and chat-list context menus share a UIKit interaction on the
rendering view. painted GPUI hitboxes select a visible bubble or chat row.
the main-thread C ABI copies its display text into a bounded in-memory
native buffer and returns an opaque selection token. UIKit owns preview and
menu layout; actions return the token to Rust for current-chat,
message-text or row-label, and permission checks. chat row menus keep their
target separate from the selected chat and read markers. Delete for all
uses the existing confirmation and worker command. the existing host poll
validates the menu; no timer, network call, disk write, or worker wait is
added. inactive and protected-data callbacks dismiss and hide native
previews before the app retains or closes its session.

native participant menus extend the same token boundary. a target binds
chat/member identity, current actions, access-block reasons, and painted
sender/Info-row bounds. native validation and action routing recheck both
screen coverage and member state. a sender tap queues UIKit primary-menu
presentation after the Rust callback returns; Info holds use the existing
context interaction. actions call the existing member operations and
confirmations. no timer, network call, storage call, or worker wait is
added to the presenter.

direct-chat Info reuses this native navigation session without a member
subject. a one-use Shell source token binds the selected direct chat; Root
checks coverage before opening. snapshots and commands require the same
active chat and unlocked phase. actions use existing session/worker paths;
verification also binds ready setup and the current identity code. the
native palette uses the shared local appearance state. the covered feed
stays ineligible for reading until return. no additional poll is added.

group Info uses the same source and native session, retaining the group
subject while a participant child is selected. its lists export 25 rows per
page; sorted member rows are cached for each snapshot generation. numbered
invitation/request actions carry their painted generation and index, and
reject a changed generation. rights changes wait for the next generation.
native fields and code/QR pages use existing app actions; UIKit only draws,
edits, confirms, and copies. return from a member clears its selection
while retaining group Info. closing on lock does not run an interactive
error path for invitation cleanup.

on iOS, the message composer is a visible UIKit text view over a GPUI
layout anchor. UIKit owns editing positions and marked text. the native
adapter sends full UTF-8 edits with a document token, replacement revision,
and increasing edit sequence to the current Rust composer. the session
continues to own per-chat drafts and send rules. a system UIKit Send button
over a separate layout anchor owns press feedback and touch activation. the
snapshot supplies its bounds and enabled state. a touch is bound to the
source document token and revision, so a chat change during the press
cannot send in the next chat. UIKit commits composition before the existing
preview-send path runs. keyboard sends use the same path. ordinary model
sync does not replace the native document.

existing main-thread host frame and poll callbacks read metadata and update
native bounds/style. text is copied from Rust only for document
replacement, and height is measured only when text, width, or font changes.
no new timer, worker, network call, or storage call is introduced. covered
chat views hide the editor; lock and profile close clear native text,
selection, composition, and undo. other inputs retain the GPUI adapter.

a closed direct chat has a read-only composer. an existing draft is
projected into a read-only GPUI text area, so selection and copy remain
available without editing or sending. the native composer snapshot is
absent; its final cleanup can still save the latest draft. Enter cannot
request a send or open a code-warning sheet while read-only. the app also
refuses a late send for Expired as a closed chat, not pending setup.
Pending retains its normal setup behavior. no new timer or worker is added.

iOS header menus use native buttons over the painted GPUI header triggers.
the main-thread bridge reads a bounded snapshot with a source token,
rectangle, title, and action masks. unchanged polls retain the token. the
Rust action callback rechecks the current visible chat, bounds, phase, and
permissions before consuming it. source containment compares rectangle
edges, preserving fractional layout dimensions without intersection
rounding. navigation, lock, or a hidden source removes the button and
dismisses the menu. UIKit keeps no messaging state and does not issue
network requests. keyboard activation is queued to the same native
presenter. each trigger is a standard system UIButton with UIMenu as its
primary action. UIKit owns its highlighting and menu lifecycle. there is no
separate presenter button or custom highlight implementation. a palette
snapshot takes the button colors from the same theme as the rendered
header, preserving color when navigation hides the native control.
unchanged polls do not reset button configuration, geometry, or enabled
state. an inactive revealed search row keeps the header menu. active list
search replaces the header and hides that menu.

the iOS chat-list search has separate revealed and active states. the
inactive row is virtual item zero, initially above the visible scroll
position. it shares list scrolling, not an outer pinned layout block. short
lists keep enough trailing extent to hide that first row. the keyboard
cursor uses the matching virtual row offset. the hidden-top anchor survives
keyboard and viewport changes through layout callbacks. a pull at the top,
or a tap on Chats, reveals a system UIButton styled as a search row at the
start of the scrolling content, without focus or a filter change. pressing
it activates the UISearchBar in the header. the native snapshot carries the
bounds, clip viewport, filter, and active flag; inactive rows reject
edit/submit events. the native row clips at the fixed list viewport and
forwards contacts to the existing GPUI scroller. a drag cancels button
activation but retains the contact until it ends. UIKit owns press
feedback, selection, marked text, clear, and keyboard input. edits update
the existing Rust filter; Return opens the first result, and Cancel or Esc
clears and closes search. Back/Esc hides an inactive row too. the native
pull recognizer dismisses active header search only; ordinary list
scrolling reveals and hides the inactive row. navigation and lock remove
native controls. no timer or I/O is added; desktop search keeps its
existing path.

## one sync pass

`Client::pass` in `crates/im-core/src/client/sync.rs`, in this order:

1. make the self group when the profile has access and none (`retry_self`);
   refresh the tokens and the key lists that are due.
2. read the self log (`sync_self`): own devices, transfers of chats, own
   data (3b), the move of the history (3c), notes. the primary gives the
   self log tokens once to each listed device (`give_tokens`, the event
   `SelfApp::Tokens`); a device that takes them sets them. a device that a
   removal took from a chat sends `SelfApp::Lost` once, and the primary
   starts a new transfer of that chat to it; a primary that lost a chat
   sends nothing. a return whose join fails keeps the chat lost for good
   and drops each outbox item of it, the deletions too (`welcomed`). the
   primary drops each transfer to a device that the list does not have
   (`advance`). a remover skips each `SelfApp::Tokens` of another device
   while its own rotated tokens are not in the self log
   (`OwnDevices::tokens_unsent`) and keeps the newest; when its own
   `tokens` append is refused, it takes that one
   (`OwnDevices::skipped_tokens`).
3. send the outbox (`flush`).
4. fetch the first page of each ready log, one batch for each gateway
   (`fetch_ready_logs`), with the logs in which a restored client waits for
   an answer.
5. for each chat by its stage: the join steps, or the read of its log and
   the commits of a group (`sync_group`, `read_log`); caps, key lists, a
   departure. a commit that takes this device from a chat marks it lost
   (`transfer::lost`); on the primary no return comes, so each outbox item
   of the chat goes, the deletions too. a return of the person on another
   device (`transfer::replaced`) does the same, for good. a lost chat takes
   no send and no deletion. a direct chat runs `sync_direct`: a saved
   rotation of its tokens first (`rotate`), then the append of its own
   commit, then the read of its log, then `rotate` again for a commit that
   this read merged and that removed a device; an append refused with
   `Unauthorized` does not stop the read. a request of a person that lost
   all devices is kept in the state (`Chat.returns`); a pass after its
   random time makes the commit (`bring_back_due`, after the read of the
   log), and the merge puts the answer into the outbox, or into the upload
   of the tree, in the same transaction. a request that waits for an old
   client, or while an own commit waits for a new token, makes no pass. a
   commit whose append reply was lost merges when the read finds its bytes
   (`Chat::is_pending_commit`); a device add or a return that waits reads
   the log before its append (`look_for_commit`), in a group and in a
   direct chat, because a refused one is dropped. the add of an own device
   that the list does not have now sends it no welcome (`added`). then, on
   a restored client, each chat into which it comes back (`comeback_at` in
   `client/comeback.rs`): read the log for an answer, and join with it, or
   write a request when one is due. the state is saved before each request
   and in the transaction of the join. after the join come the rekey, the
   rotation, and the own name, one commit at a time, each with a sync of
   the chat. the old history of a chat moves in after that
   (`join_restored`). `watch` covers these logs, so an answer wakes the
   client, and the weekly request goes in a pass of the heartbeat.
6. the history to and from own devices (`upload_history`,
   `download_history`), the first sync of own data, the read markers.
7. send the self outbox (`flush_self`; an event refused with `Unauthorized`
   stays and waits for new tokens; an own tokens record refused for good
   also stays and is sealed again at the next pass), then the outbox again;
   the asks for access (`sync_asks`).

a removal of a device (`remove_device`) runs the rotation of the self log
tokens (`rotate_self`) when the remover holds the manage token: the new
tokens go to the server (old manage token, then new; both refused means
another device rotated first), then the commit is appended, then
`SelfApp::Tokens` goes out in the new epoch. the rotation is saved with the
commit, so a restart goes on with it. a read of an older `Tokens` record
does not overwrite the tokens of the remover. in a group where the remover
holds the manage token, the commit of the sweep (`remove_leaves`) is a
rotating one: the group tokens rotate on the server before its append, and
the access records go after its merge. in a direct chat, the device that
holds the manage token rotates when it merges or reads the removal, if the
peer named `direct-access-v1`, and sends `direct_access` records after it.
a text or a device add of a direct chat that the service refuses with
`Unauthorized` waits in the outbox for the new token; a group text waits
too, and a group device add refused so is dropped (backlog).

a pass with no new record decodes and writes no state
(`a_quiet_pass_decodes_and_writes_no_state`), but it still sends one
`fetch` for each log of each chat and of the self group. before the async
I/O stage a pass ran each second, so a profile with N chats sent about N +
1 requests each second, and three idle clients kept `tnomd` at about 2 % of
a CPU core (measured on 2026-12-02). now an idle client sends one `watch` a
minute to each server (`an_idle_client_sends_no_fetch`), and the idle CPU
of `tnomd` with three clients is near zero (live check on 2026-12-03).

## the path of a message

1. `Client::send` seals the text with MLS (`App::Text`), puts it into the
   history (`Queued`) and the outbox, and saves the state in one vault
   transaction; then `Client::push` sends the outbox. a new group member
   with SEND can queue text after its welcome, before its write token
   arrives. the flush skips that text until an access record supplies the
   token. other records and chats proceed. queued text survives a restart
   and needs no manual retry.
2. the outbox appends the record to the log of the chat (`append` with the
   write token); the reply gives its `seq`, and the entry becomes
   `ServerAccepted`.
3. the server wakes the `watch` of each other member on that log; its
   watcher wakes its worker, which runs a pass at once: `fetch` with the
   read token, MLS open, the history, a receipt record.
4. the worker sends a new snapshot to the screen.

so a message reaches an online peer within the round trips
(`a_text_wakes_the_peer_at_once`: under one second); with a server of
before `watch-v1`, within about one second plus the round trips.

## storage

- a vault refuses a newer format and takes an older one to its version at
  open (`Vault::open`, [storage.md](storage.md)).
- each profile is one SQLCipher vault (`vault.db`, key wrapped by the
  password in `key.bin`); `profile.lock` lets one process open it. the
  vault holds the MLS storage, the client state record (`client-state-v2`,
  at most `MAX_STATE`, 16 MiB, with no history), the history of each chat
  in chunks of 256 entries (`history/<chat>/<n>`), and other records
  ([storage.md](storage.md)).
- the vault caches the decoded client state; each transaction starts from
  the cached value, and a history entry is shared (`Arc`), so a change
  copies only what it changes.
- the server keeps its data in a vault of the same kind: logs, records,
  join boxes, access, and the transfer logs.

## limits and where they are set

| limit | value | where |
| --- | --- | --- |
| connections of `tnomd` at one time | 10000 | `--max-connections` |
| an idle connection of `tnomd` | closes after 120 s | `--idle-timeout` |
| a `watch` | 1024 logs, 60 s | `MAX_WATCH_LOGS`, `MAX_WATCH_WAIT`, `im-wire` |
| a frame on the wire | 512 KiB | `MAX_FRAME`, `im-wire/src/lib.rs` |
| a record (envelope) | 256 KiB | `MAX_ENVELOPE`, `im-wire` |
| a text | 32 KiB | `MAX_TEXT`, `im-wire` |
| records of one fetch | 32 | `MAX_FETCH`, `im-wire` |
| a chat log | 64 MiB, oldest dropped | `LOG_BYTES`, `im-server/src/lib.rs` |
| appends to a chat log | 300 and 16 MiB a minute | `RATE_APPENDS`, `RATE_BYTES` |
| retention of a record | 14 days | `RETENTION` |
| an idle log | removed after 8 weeks | `IDLE_LOG` |
| logs of a server | 100 000 | `MAX_LOGS` |
| a transfer log | 2 GiB, 64 MiB a minute, 7 days | `--transfer-log-bytes`, `--transfer-rate`, `objects.rs` |
| all transfer logs | 4 GiB | `--transfer-total-bytes` |
| all records of a server | 8 GiB | `--total-bytes` |
| the wait before a member brings a person back | a random 0 to 10 s | `RETURN_WAIT`, `client/bring_back.rs` |
| a request to come back | one for each person of a chat, 14 days, 4096 bytes | `RETURN_LIFE`, `MAX_REQUEST` (`client/return_record.rs`) |
| the requests of a restored client | one for each chat, again after 7 days or a bad answer, at most 3 in 24 hours; no new one for a departing chat | `ASK_AGAIN`, `MAX_ASKS`, `client/comeback.rs` |
| the client state record | 16 MiB | `MAX_STATE`, `im-core/src/client/state.rs` |
| chats of a profile | 128 | `MAX_CHATS` |
| the outbox | 1000 | `MAX_OUTBOX` |
| a network request | 10 s | `TIMEOUT`, `im-net/src/deadline.rs` |
| the sync pass | on a wake; 1 s after a command; 300 s heartbeat | `HEARTBEAT`, `POLL_EVERY`, `worker.rs` |
| the sync pass with no `watch-v1` | each 1 s | `POLL_EVERY`, `worker.rs` |
| the pause of a watcher | 1 s, doubled up to 5 s, and up to a fifth more | `FIRST_BACKOFF`, `MAX_BACKOFF`, `watcher.rs` |
| an archive of the profile | each 7 days, after a new copy of the keys at most one each hour, looked at each hour | `WEEK`, `HOUR`, `backup_state.rs`; `CHECK_EVERY`, `im-app/src/backup.rs` |
| the stop of a Tor | waits for its tasks at most 5 s | `STOP_WAIT`, `im-tor/src/lib.rs` |

the access limits (chat budget, invitations, daily registrations, token
batches) are flags of `tnomd`; see README.md, "access settings of the
server".

## where the system blocks or waits today

- the server: one global lock for all requests (one at a time); the
  connections are tasks.
- the client: the worker blocks on the network and on the vault for the RPC
  work of a pass; a slow RPC delays commands behind it. pending transport
  setup runs separately and does not hold up other servers.
- the client core stays synchronous: a pass blocks the worker, and a
  watcher is a thread with a blocking connection. an async client core
  (part 2 of the async I/O stage) is out of release 0.1
  ([plans](superpowers/README.md)).

## links and references

- [project instructions](../AGENTS.md)
- [model of chats, people, and devices](model.md)
- [code map](code-map.md)
- [feature map](features.md)
- [protocol](protocol.md)
- [storage](storage.md)
- [threat model](threat-model.md)
- [coding style](rules/code.md)
