# Tor: onion servers and bridges

## intent

an operator can hide the address of a server, and the people who use it can
reach it where the network is censored. the server is a Tor v3 onion
service; the clients reach it through Tor. censorship of the network has no
address to block, and a person in a network that blocks Tor uses a bridge.

an onion service hides both ends: the client does not learn the IP of the
server, and the server does not learn the IP of the client. so an onion
server hides the server and its people at once.

this is a feature of release 0.1.

## goals

1. `tnom` and `tnom-gui` reach a server with a `.onion` address through
   Tor, with Tor built into the client (Arti). no Tor program to install.
1. the address decides the path, with no setting: a `.onion` address goes
   only through Tor; an IP address or a DNS name goes only directly. one
   profile can hold servers of both kinds at the same time.
1. no leak: a `.onion` address never goes to the system resolver and never
   to a direct connection. when Tor is not ready, the onion server waits;
   nothing falls back.
1. bridges, set by the person: off (default), the built-in Snowflake, or
   own bridge lines (`obfs4 ...`, `webtunnel ...`). they can be set before
   the first connection, so that a first start in a censored network works.
1. the server needs no Tor code: `tnomd` listens on localhost or on a
   docker network, and a standard `tor` program next to it publishes the
   onion service. `--public-endpoint NAME.onion:PORT` puts the onion
   address into the codes.
1. a person sees the state: Tor bootstrap progress, and for each server
   "via Tor", "waiting for Tor", or the usual state.

## non-goals

- Tor to a server with a direct address (it hides only the client from an
  operator that chose to be public). it can come later as its own feature.
- Tor code in `tnomd` (an onion service in the server process).
- the iOS client: out of 0.1. Arti builds for iOS, but a bridge program
  cannot run there; that needs its own design.
- an async client core: the client core stays synchronous on its worker
  thread; only the Tor part runs on tokio.
- the move of an existing server from a direct address to an onion address
  for profiles that already use it.

## anti-goals

- any path that sends a `.onion` address or its traffic outside Tor: a DNS
  lookup or a direct connection. the address in a local log line is not a
  leak.
- a manual mode switch for each server: the address already says the mode,
  and a switch only adds a way to be wrong.
- a client that needs a separate Tor program for 0.1.

## approaches

1. **Arti built into the clients** (chosen). the client starts Arti in the
   process, on its own tokio runtime. one program for the person; bridges
   and the state are in the client. cost: a large dependency (some hundreds
   of crates, 10 to 15 MB), 10 to 30 s for the first bootstrap, and the
   bridge programs (Go) to build, ship, and sign.
1. an external Tor through SOCKS5 (`tor` or Tor Browser on
   `127.0.0.1:9050`). little code and the mature C Tor, but each person
   installs and runs Tor, and the bridges live outside the client. dropped:
   the people of 0.1 are friends, not operators.
1. SOCKS5 first, Arti later. dropped: two paths to keep for a short gain.

for the mode: a mode set by the person for each server, and a profile
default for new servers, were considered. dropped for the rule by address,
which has nothing to set and no first connection on the wrong path.

## design

### client: the path by address

- `crates/im-net` gets one decision point before `tls::dial`: a host that
  ends in `.onion` (any case) goes to the Tor dialer; any other host goes
  to the direct dialer as today. the direct dialer refuses a `.onion` host
  before any lookup, so a fault elsewhere cannot leak it to DNS.
- the Tor dialer gives a byte stream to the onion service; TLS with the
  pinned key runs over it as today. the pin stays the proof of the server;
  Tor adds the hidden path. the rest of the client (`Mailboxes`, the
  watchers, the sync pass, MLS) does not change.
- the Tor dialer: one `arti_client::TorClient` for each process, on a tokio
  runtime of its own thread, started at the first request to an onion
  server. its stream comes to the blocking side as a channel with the same
  deadlines as a TCP channel. (my call: a local socket pair with a copy
  task on the runtime keeps the existing TLS and deadline code; the builder
  can choose another bridge if it keeps the deadlines.)
- each gateway uses its own Tor isolation, so two servers cannot link the
  person by a circuit.
- the deadlines: a request over Tor keeps `TIMEOUT`; a connect while Tor
  bootstraps waits for the bootstrap up to 60 s, then fails like a down
  server (my call). the reconnect pauses of the worker stay.
- an endpoint in a code, a voucher, or an `objects` reply follows the same
  rule, because each goes through the same dial.

### client: Tor state on disk

- Arti keeps its state (guards) and its cache (directory) in a folder of
  the profile, next to the vault. these files are not encrypted; they show
  that the profile uses Tor and which guards it has. the threat model says
  so.
- Arti starts only when a server of the profile needs it. a profile with no
  onion server runs no Tor.

### client: bridges

- the bridge setting of a profile: off, Snowflake, or a list of own bridge
  lines. it lives in the encrypted profile (a vault record, so that the
  form of the client state does not change).
- Snowflake has a built-in configuration (broker, front domains, ICE
  servers), taken from the built-in bridges of Tor Browser at the time of
  the release and kept in one file of the repository.
- obfs4 and webtunnel lines go to `lyrebird`; Snowflake goes to
  `snowflake-client`. Arti starts them as managed pluggable transports.
  both programs are built from their upstream sources at a pinned version
  and shipped next to `tnom` and inside the `.app` of `tnom-gui`, signed
  with it.
- a change of the bridges restarts the Tor client of the process.
- the first start: after the password and before the code, the person can
  open the Tor settings ("Tor settings" in `tnom-gui`; in `tnom`, the
  `/tor` command and the flags `--snowflake` and `--bridges FILE`).

### client: what a person sees

- a status of Tor: off (not needed), connecting N %, ready, or failed with
  a reason (no bridge reached, a bridge program is missing).
- each onion server shows "via Tor"; while Tor is not ready it shows
  "waiting for Tor", not "offline".
- `tnom`: `/tor` shows the status and the bridges; `/tor snowflake`,
  `/tor bridges` (enter lines), `/tor off`. `/status` names the path of
  each server.
- `tnom-gui`: a Tor section in the settings, with the same choices, and the
  path of each server in the server list.

### server

- no new code path in `tnomd` for Tor. two checks at start:
  - `--public-endpoint` accepts `NAME.onion:PORT` (a v3 name: 56 characters
    of base32);
  - when the public endpoint is an onion address, an `--objects-endpoint`
    must be an onion address too, else `tnomd` refuses to start: a direct
    address there would give away the host.
- a sample `docker-compose.yml`: `tnomd` on the internal network with no
  published port, and `tor` with `HiddenServiceDir` and
  `HiddenServicePort 443 tnomd:7443`. the keys of the onion service live in
  a volume; `docs/server-service.md` tells how to back them up (the onion
  address is the key).

### documents

README (usage, the flags with defaults and examples), `docs/features.md`,
`docs/architecture.md` (the connections of a client), `docs/protocol.md`
(an endpoint can be an onion address), `docs/threat-model.md` (what Tor
hides and what it does not: the timing of the server, the Tor state on
disk, a bridge that knows the client IP), `docs/server-service.md`,
`docs/release.md` (scope), `docs/code-map.md` for new modules.

## tests

- the decision point: a `.onion` endpoint goes to the Tor dialer; a direct
  endpoint never does; the direct dialer refuses a `.onion` host before a
  lookup (a resolver hook counts zero lookups).
- with Tor not ready, an onion server shows "waiting for Tor" and no direct
  connection is made.
- end to end with a test Tor dialer that connects to a local `tnomd`: two
  clients chat through an onion endpoint, and a third server with a direct
  address works in the same profile.
- `tnomd` start checks: an onion public endpoint passes; an onion public
  endpoint with a direct objects endpoint is refused.
- the bridge setting round trips and survives a reopen; a missing bridge
  program gives its reason.
- an ignored live test (`--ignored`) over the real Tor network to a test
  onion service, with and without Snowflake, for a manual run before the
  release.

## left to the builder

- the Arti version and features (`onion-service-client`, `pt-client`,
  `static`), the build of `lyrebird` and `snowflake-client` (versions,
  targets for macOS arm64 and x86_64 and Linux), and where the build
  scripts live.
- the bridge between the Arti stream and the blocking channel, within the
  deadline rules above.
- the texts of the status lines, in the style of the existing lines.

## links and references

- [release 0.1](../../release.md)
- [architecture](../../architecture.md)
- [threat model](../../threat-model.md)
- [project: Tor stage M4](../../../PROJECT.md)
- [server under a supervisor](../../server-service.md)
