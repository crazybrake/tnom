# native Info for an iOS group

## approved scope

the owner accepted direct Info on iPhone and asked for group settings in
the same style. use full-screen UIKit push, Back, and swipe navigation.
keep the group's operations and permissions; do not add appearance.

## behavior

the native grouped list shows the group title, own group name, local name
where the existing phone view offers it, members, server, invitations,
requests, admin rights, and Leave group. title edits keep the current phone
owner gate. member rows push the existing native participant profile;
return keeps group Info open. own rows identify the person without opening
member actions. removal or departure of a selected member returns to Info.

name forms use native fields, immediate focus, Return/Save, and system
editing. reusable links keep the existing uses/days defaults and limits and
the fixed approval rule. generated invitation codes have native Copy,
selection, and a QR image when encodable. revoke and leave require native
confirmation. requests retain their note and comparison code. owner leave
keeps its transfer-first reason. admin rights wait for a new snapshot
before another change. lists use pages of 25 rows, keeping snapshots and
native list work bounded while preserving access to every row.

## binding and checks

reuse the current Rust session and ABI. group Info is a group subject;
member child pages bind the current member ID within that subject. all
writes recheck the group, setup, permission, and pending operation.
numbered invitation/request actions bind the painted snapshot generation
and row; a changed snapshot rejects the old row action. members bind their
ID. lock, logout, chat changes, and deletion close the flow. retain the
draft, prior keyboard, source focus, and covered-feed read gate. no new
worker, timer, persistence, or protocol operation is added.

## verification

named Rust tests cover title/name operations, permissions, pending writes,
owner leave, numbered-row generation, pagination, member child return, and
source routing. native fixture tests cover group forms, Return, members,
rights, invitations, requests, confirmation, and swipe return. the existing
hardware-keyboard limitation stays explicit. iOS remains outside 0.1.

## links and references

- [model](../../model.md)
- [plan](../plans/2026-12-11-ios-group-info.md)
- [iOS guide](../../../apps/ios/AGENTS.md)
