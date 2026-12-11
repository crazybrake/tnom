# Tor for the iOS client

## approved scope

the owner requested rebase onto master and the Tor support already present
there. the accepted UIKit chat Info work and the two new privacy backlog
items stay in this branch. shake lock and the decoy are not implemented. QR
handoff remains its recorded defect; the current code has no `tnom:` scene
handler or URL registration.

## transport boundary

reuse the master routing, worker, status, deadlines, isolation, settings,
and encrypted bridge record. an onion address goes only through Tor; other
addresses retain their existing direct path. Arti remains in-process on its
existing runtime and starts on demand. the iOS worker uses the real Arti
factory instead of its unsupported-platform placeholder.

macOS and Linux keep managed bridge executables. iOS uses a pinned,
checksum-verified IPtProxy XCFramework in the same process. its loopback
SOCKS endpoints are configured as unmanaged Arti transports. preserve the
built-in Snowflake lines and automatic fallback, plus own obfs4/WebTunnel
lines. unsupported transports are refused; no clear-network fallback is
introduced. no helper executable or external VPN app is required.

## lifetime and storage

the native adapter serializes controller access and uses one active
controller. transport leases bind ports to an Arti generation. stopping an
old generation cannot stop a newer one. release listeners at Tor stop,
bridge change, profile lock, and failed construction. IPtProxy registers
transports globally and supports one controller per process. the current
iOS app has one default profile path. reuse that controller across
stop/start and refuse another state directory, rather than mixing profile
caches. a future profile-switch design must replace this upstream
limitation before enabling multiple bridge profiles. no transport starts in
the plain Arti mode or for a profile with no onion server.

bridge settings stay in the existing encrypted record. native transport
state goes under the profile's Tor directory in the private iOS container;
logging is disabled. document the existing Arti cache exposure from master
and any verified native shutdown limit. do not persist codes or chat data
in the adapter. no work is dispatched to the UIKit main thread.

## connection indication

the chat header and chat-list header show Connecting with an animated
indicator while the worker reports Tor bootstrap. a chat shows Tor status
only for its own onion gateway; a direct chat keeps its independent status.
progress and failure come from existing worker events. a failure replaces
the busy indicator; ready restores the normal header. reduced motion
retains the text without the looping animation. no additional network poll
is introduced.

## system-camera URL handoff

the owner also requested registration of `tnom:`. keep the same envelope
and existing code confirmation: register the custom scheme, handle both
scene startup contexts and later URL contexts, bound input to 4096 bytes,
and validate the envelope before changing a form. keep only the last
pending code in zeroized memory. it waits for unlock, survives disposal of
the locked native screen, and is never logged or saved to disk. first setup
selects the matching code form and leaves advanced mode. a link never
submits itself or bypasses device comparison or approval. Camera and Photos
are the readers; no in-app camera reader is added.

## checks

start with rebase regressions and named transport-configuration/lifetime
tests. check desktop managed configuration unchanged and iOS unmanaged
configuration, selected protocols, failure cleanup, and stale lease stops.
exercise native start/stop without contacting a public bridge, then check
simulator/device builds and the existing iOS UI suites affected by rebase.
run relevant worker routing, Tor state/fallback, TLS/onion, and GUI status
checks. do one full workspace run before final review. live onion and
Snowflake checks are separate from offline and fixture results.

## links and references

- [master Tor design](2026-12-10-tor-design.md)
- [plan](../plans/2026-12-11-ios-tor.md)
- [mobile transport guide](https://guide.onionmobile.dev/tor-on-ios/iptproxy-pluggable-transports)
- [IPtProxy](https://github.com/tladesignz/IPtProxy)
