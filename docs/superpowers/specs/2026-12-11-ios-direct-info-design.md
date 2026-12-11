# native Info for an iOS direct chat

## approved scope

the owner clarified that the old screen is Info opened by tapping the
direct-chat header. reuse the accepted full-screen UIKit participant flow,
with push, Back, and swipe return. keep the source chat, draft, prior
keyboard state, and covered-feed read gate. desktop and group Info are
outside this change. group participant pages get no appearance controls.

## direct-chat content

show the local chat name, identity state, Verify, available server-access
actions and their reasons, the current server and invitation balance, and
Delete chat. local name editing uses a native field with immediate focus,
Return/Save, and standard editing. Verify stays disabled while the peer
connection is pending, with the existing explanation, and updates when the
connection becomes ready. changed identity is visible. verification
confirmation checks the same current code. deletion uses the existing
confirmed Leave operation and its all-devices explanation.

preserve local appearance choices for this direct chat in a native page:
Background and Chat circle, each with Default and the existing palette.
reuse existing encrypted appearance storage and actions; no new setting,
protocol operation, thread, timer, or plaintext persistence is added.

## binding and checks

the header prepares a token bound to the selected direct chat. Root checks
that source before opening the native session. every snapshot and command
rechecks chat identity, kind, setup, and operation availability. chat
switches, saved-chat selection, lock, and deletion invalidate the flow.
existing group-member commands retain their member binding.

named Rust tests cover pending/ready verification, stale verification code,
rename, access reasons, deletion, colors, wrong kind/chat, and header
routing without opening GPUI Info. native fixture tests cover the direct
Info rows, native name Return, deletion confirmation, appearance selection,
and Back/swipe. the hardware Escape limitation stays explicit. iOS is
outside release 0.1; its scope and scenario marks do not change.

## links and references

- [iOS guide](../../../apps/ios/AGENTS.md)
- [iOS behavior](../../ios.md)
